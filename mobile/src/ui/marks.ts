import MarkdownIt from 'markdown-it'
import cjk from 'markdown-it-cjk-friendly'
import { embedsAlone, keyOf, readEmbed, type Embed } from '../desk/embed'
import { rows } from '../desk/items'
import type { Picture } from '../desk/types'

export type Token = ReturnType<MarkdownIt['parse']>[number]
/** `most` is how many of its lines show, if not all. */
export type Node = { token: Token; children: Node[]; most?: number }

const answers = new MarkdownIt({ linkify: true, breaks: true }).use(cjk)
export const normalizeLink = answers.normalizeLink

// Files are named by their paths, as `![](file:///tmp/a.png)`.
const isValid = answers.validateLink
answers.validateLink = (url) => /^file:\/\//i.test(url) || isValid(url)

/** `<img>` is a picture as `![]()` is, and `<iframe>` a link. */
function putEmbed(embed: Embed, push: (type: string, tag: string, nesting: -1 | 0 | 1) => Token): void {
  if (embed.kind === 'image') {
    const token = push('image', 'img', 0)
    token.content = embed.alt
    token.attrs = [['src', embed.src], ['width', embed.width]]
  } else {
    push('link_open', 'a', 1).attrs = [['href', embed.url]]
    push('text', '', 0).content = embed.title
    push('link_close', 'a', -1)
  }
}

// Other HTML stays as it is written.
answers.inline.ruler.before('autolink', 'embed', (state, silent) => {
  if (state.src[state.pos] !== '<') {
    return false
  }
  const closing = /^<\/iframe\s*>/i.exec(state.src.slice(state.pos, state.pos + 16))
  const read = closing ? undefined : readEmbed(state.src, state.pos)
  if (!closing && !read) {
    return false
  }
  if (!silent && read) {
    putEmbed(read.embed, (...token) => state.push(...token))
  }
  state.pos = closing ? state.pos + closing[0].length : read!.end
  return true
})

/** Tells names that are called with an `@` from other text. They are given as `names`. */
answers.core.ruler.push('mentions', (state) => {
  const { names }: { names?: string[] } = state.env
  if (!names?.length) {
    return
  }
  const all = [...names].sort((a, b) => b.length - a.length)
  const called = new RegExp(`(@(?:${all.map((name) => name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')}))`, 'i')
  for (const block of state.tokens) {
    block.children = block.children?.flatMap((token) => {
      if (token.type !== 'text' || !called.test(token.content)) {
        return [token]
      }
      return token.content.split(called).map((content, at) => {
        const part = new state.Token(at % 2 ? 'mention' : 'text', '', 0)
        part.content = content
        return part
      })
    }) ?? null
  }
})

/** For what other sessions send. It may as well be a log or be full of paths, so what only looks
 * like a mark stays as it was written. */
const letters = new MarkdownIt({ linkify: true, breaks: true })
  .use(cjk)
  .disable(['code', 'lheading', 'reference', 'autolink', 'entity'])
// Or `main.rs` would be a page in Serbia.
letters.linkify.set({ fuzzyLink: false, fuzzyEmail: false })
letters.normalizeLinkText = (url) => url
letters.validateLink = answers.validateLink

// Among words or indented, a tag is part of what is said or of a log.
letters.block.ruler.before(
  'paragraph',
  'embed',
  (state, from, to, silent) => {
    const start = state.bMarks[from]! + state.tShift[from]!
    const line = state.src.lastIndexOf('\n', start - 1) + 1
    if (state.src[start] !== '<' || /[ \t]/.test(state.src[line]!)) {
      return false
    }
    const text = state.src.slice(start, state.eMarks[to - 1])
    const read = embedsAlone(text)
    if (!read) {
      return false
    }
    if (!silent) {
      state.line = from + text.slice(0, read.end).split('\n').length
      state.push('paragraph_open', 'p', 1)
      const inline = state.push('inline', '', 0)
      const children: Token[] = []
      for (const embed of read.embeds) {
        putEmbed(embed, (...of) => children[children.push(new state.Token(...of)) - 1]!)
      }
      inline.children = children
      state.push('paragraph_close', 'p', -1)
    }
    return true
  },
  { alt: ['paragraph'] }
)

letters.inline.State = class extends letters.inline.State {
  /** `__init__.py`, `a/**` and `2*3*4` emphasize nothing. The desktop has the same rules in
   * `markdown.rs`. */
  override scanDelims(start: number, canSplitWord: boolean) {
    const run = super.scanDelims(start, canSplitWord)
    const before = this.src[start - 1] ?? ' '
    const after = this.src[start + run.length] ?? ' '
    const one = run.length === 1
    const marks = this.src[start] !== '_'
    const opens = !/[\w/\\]/.test(before) && !/[,;:)\]}|]/.test(after) && !(/['"]/.test(before) && before === after)
    const isGlob = one && (before === '.' || /[/.]/.test(after))
    return {
      ...run,
      can_open: run.can_open && marks && opens && !isGlob,
      can_close: run.can_close && marks && before !== '/' && !/[\w/]/.test(after)
    }
  }
}

// A backslash is shown, and what follows it is no mark.
letters.inline.ruler.at('escape', (state, silent) => {
  if (state.src[state.pos] !== '\\') {
    return false
  }
  const length = /[!-/:-@[-`{-~]/.test(state.src[state.pos + 1] ?? '') ? 2 : 1
  if (!silent) {
    state.pending += state.src.slice(state.pos, state.pos + length)
  }
  state.pos += length
  return true
})

// Lines keep their indentation.
letters.inline.ruler.at('newline', (state, silent) => {
  if (state.src[state.pos] !== '\n') {
    return false
  }
  if (!silent) {
    state.push('softbreak', 'br', 0)
  }
  state.pos++
  return true
})

// Numbers stay the ones that were written.
letters.core.ruler.push('numbers', (state) => {
  for (const token of state.tokens) {
    if (token.type === 'list_item_open' && token.info) {
      token.meta = token.info + token.markup
    }
  }
})

/** Puts what lies between an opening and a closing token inside the first. */
function nest(tokens: Token[]): Node[] {
  const root: Node[] = []
  const open: Node[][] = [root]
  for (const token of tokens) {
    if (token.nesting < 0) {
      open.pop()
      continue
    }
    const node: Node = { token, children: [] }
    open.at(-1)?.push(node)
    if (token.nesting > 0) {
      open.push(node.children)
    }
  }
  return root
}

export const inlineOf = (node: Node | undefined): Node[] => nest(node?.token.children ?? [])

export const words = (nodes: Node[]): string =>
  nodes.map((node) => node.token.content + words(node.children)).join('')

export const readAnswer = (text: string, names?: string[]): Node[] => nest(answers.parse(text, { names }))
export const readLetter = (text: string): Node[] => nest(letters.parse(text, {}))

const isBreak = ({ type }: Token): boolean => type === 'softbreak' || type === 'hardbreak'

/** Whether it has no Markdown in it, so that it is best shown as it is. */
export const isPlain = (nodes: Node[]): boolean =>
  nodes.every(
    ({ token, children }) =>
      token.type === 'paragraph_open' &&
      !!children[0]?.token.children?.every((part) => part.type === 'text' || isBreak(part))
  )

const imagesIn = (nodes: Node[]): Token[] =>
  nodes.flatMap((node) =>
    node.token.type === 'image' ? [node.token] : imagesIn(node.token.type === 'inline' ? inlineOf(node) : node.children)
  )

/** The pictures that came with a letter, and how many stand in its text. */
export function picturesOf(nodes: Node[], told: Picture[]): { within: number; beside: Picture[] } {
  const images = imagesIn(nodes)
  const keys = new Set(images.map((token) => keyOf(token.attrGet('src') ?? '', normalizeLink)))
  return {
    within: images.length,
    beside: told.filter(({ src }) => src === null || !keys.has(keyOf(src, normalizeLink)))
  }
}

const linesIn = (nodes: Node[]): string =>
  nodes
    .map(({ token, children }) => (isBreak(token) ? '\n' : token.type === 'image' ? '' : token.content + linesIn(children)))
    .join('')

/** What stands for a letter that is folded: its first line without marks, after the title if it
 * begins with one. The desktop has the same rules in `markdown.rs`. */
export function letterStart(nodes: Node[]): string {
  let title: string | undefined
  let line: string | undefined
  // Something without words, or that needs more room, for when there is nothing else.
  let other: string | undefined
  const note = (lines: string[]): void => {
    other ??= lines.map((text) => text.trim()).find(Boolean)
  }
  const read = (list: Node[]): void => {
    for (const { token, children } of list) {
      if (line !== undefined) {
        return
      }
      if (token.type === 'fence') {
        note(token.content.split('\n'))
      } else if (token.type === 'table_open') {
        note(children[0]?.children[0]?.children.map((cell) => words(inlineOf(cell.children[0]))) ?? [])
      } else if (token.type === 'heading_open' && title === undefined && other === undefined) {
        title = linesIn(inlineOf(children[0])).trim() || undefined
      } else if (token.type === 'inline') {
        const inside = inlineOf({ token, children })
        note(imagesIn(inside).map((image) => image.content))
        const lines = linesIn(inside).split('\n')
        line = lines.find((text) => /[\p{L}\p{N}]/u.test(text))?.trim()
        note(lines)
      } else {
        read(children)
      }
    }
  }
  read(nodes)
  const start = title && line ? `${title} · ${line}` : (title ?? line ?? other ?? '')
  // No phone shows more in one line.
  return start.slice(0, 200)
}

/** About how many lines it takes on a narrow phone, see `rows`. */
export function linesOf(nodes: Node[], scale = 1): number {
  return nodes.reduce((sum, { token, children }) => {
    switch (token.type) {
      case 'inline':
        return sum + rows((token.children ?? []).map((part) => (isBreak(part) ? '\n' : part.content)).join(''), scale)
      case 'fence':
        return sum + token.content.replace(/\n$/, '').split('\n').length
      case 'table_open':
        return sum + children.reduce((count, part) => count + part.children.length, 0)
      case 'hr':
        return sum + 1
      default:
        return sum + linesOf(children, scale)
    }
  }, 0)
}

/** Its first `most` lines. */
export function firstLines(nodes: Node[], most: number, scale = 1): Node[] {
  const first: Node[] = []
  for (const node of nodes) {
    if (most <= 0) {
      break
    }
    const lines = linesOf([node], scale)
    if (lines <= most) {
      first.push(node)
    } else if (/^(bullet_list|ordered_list|list_item|blockquote)_open$/.test(node.token.type)) {
      first.push({ ...node, children: firstLines(node.children, most, scale) })
    } else {
      first.push({ ...node, most })
    }
    most -= lines
  }
  // A title without what it is about says nothing.
  while (first.length > 1 && first.length < nodes.length && first.at(-1)!.token.type === 'heading_open') {
    first.pop()
  }
  return first
}
