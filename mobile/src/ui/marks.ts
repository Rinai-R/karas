import MarkdownIt from 'markdown-it'
import cjk from 'markdown-it-cjk-friendly'
import { readEmbed } from '../desk/embed'
import { rows } from '../desk/items'

export type Token = ReturnType<MarkdownIt['parse']>[number]
/** `most` is how many of its lines show, if not all. */
export type Node = { token: Token; children: Node[]; most?: number }

const answers = new MarkdownIt({ linkify: true, breaks: true }).use(cjk)
export const normalizeLink = answers.normalizeLink

// Files are named by their paths, as `![](file:///tmp/a.png)`.
const isValid = answers.validateLink
answers.validateLink = (url) => /^file:\/\//i.test(url) || isValid(url)

/** `<img>` is a picture as `![]()` is, and `<iframe>` a link. Other HTML stays as it is written. */
answers.inline.ruler.before('autolink', 'embed', (state, silent) => {
  if (state.src[state.pos] !== '<') {
    return false
  }
  const closing = /^<\/iframe\s*>/i.exec(state.src.slice(state.pos, state.pos + 16))
  const read = closing ? undefined : readEmbed(state.src, state.pos)
  if (!closing && !read) {
    return false
  }
  if (!silent && read?.embed.kind === 'image') {
    const token = state.push('image', 'img', 0)
    token.content = read.embed.alt
    token.attrs = [['src', read.embed.src], ['width', read.embed.width]]
  } else if (!silent && read?.embed.kind === 'page') {
    state.push('link_open', 'a', 1).attrs = [['href', read.embed.url]]
    state.push('text', '', 0).content = read.embed.title
    state.push('link_close', 'a', -1)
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
  return first
}
