import MarkdownIt from 'markdown-it'
import cjk from 'markdown-it-cjk-friendly'
import { embedsAlone, keyOf, readEmbed, readHtmlBlock, readTag, type Embed } from '../desk/embed'
import { rows } from '../desk/items'
import { latexToUnicode, looksLikeCurrency, script } from '../desk/latex'
import { MARK, calloutOf, readLine, readReply, type Callout, type Piece } from '../desk/reply'
import type { Picture } from '../desk/types'

export type Token = ReturnType<MarkdownIt['parse']>[number]
/** `most` is how many of its lines show, if not all. */
export type Node = { token: Token; children: Node[]; most?: number }

/** What is known of a token besides what Markdown says. */
export type Meta = {
  /** The tags of HTML a text is in, and where the last link of them leads. */
  tags?: string[]
  href?: string
  /** Its end is there. An answer that is still written may lack it. */
  closed?: boolean
  callout?: Callout
  title?: Token
  /** Its first line as it was written, where it has no title. */
  written?: Token
  done?: boolean
}
export const metaOf = (token: Token): Meta => (token.meta ?? {}) as Meta

type Env = { names?: string[]; pieces?: Piece[] }

/** So many of them in a line, or so wide an indentation, come from no one who writes. */
const MANY = /^(?:[ \t]*(?:[>*+-]|\d+[.)])){40}|^[ \t]{80}/m
const MARKS = /^(?:[ \t]*(?:>|(?:[*+-]|\d+[.)])(?=[ \t])))*[ \t]*/

/** Leaves out the marks that only nest deeper than is shown. The parser drops what is within more
 * than a hundred. */
function withoutDeepest(text: string): string {
  if (!MANY.test(text)) {
    return text
  }
  let fence: string | undefined
  return text
    .split('\n')
    .map((line) => {
      const marks = MARKS.exec(line)![0]
      const [mark] = /^(?:`{3,}|~{3,})/.exec(line.slice(marks.length)) ?? []
      const isCode = !!fence
      if (mark) {
        fence = !fence ? mark : mark.startsWith(fence) ? undefined : fence
      }
      // Of a line of nothing else, such as `- - -`, they are what it says.
      if (marks.length === line.length || (isCode && !marks.includes('>'))) {
        return line
      }
      const each = marks.match(/[ \t]*(?:[>*+-]|\d+[.)])|[ \t]+$/g) ?? []
      const kept = each.length > 40 ? [...each.slice(0, 40), ' '].join('') : marks
      return kept.replace(/^[ \t]{80,}/, (blank) => blank.slice(0, 80)) + line.slice(marks.length)
    })
    .join('\n')
}

const answers = new MarkdownIt({ linkify: true, breaks: true, html: true }).use(cjk)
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

/** Each `$` is looked for its other half, which may never come. */
const LONGEST_INLINE = 2000

// As pulldown-cmark reads it on the desktop: no space right within, and braces in pairs.
answers.inline.ruler.before('escape', 'math', (state, silent) => {
  const { src, pos, posMax } = state
  if (src[pos] !== '$') {
    return false
  }
  const mark = src[pos + 1] === '$' ? '$$' : '$'
  const from = pos + mark.length
  if (mark === '$' && /^\s?$/.test(src.slice(from, Math.min(from + 1, posMax)))) {
    return false
  }
  let depth = 0
  let end = from
  const most = Math.min(posMax, from + LONGEST_INLINE)
  for (; end < most && depth >= 0 && (depth || src[end] !== '$'); end++) {
    const c = src[end]
    depth += c === '{' ? 1 : c === '}' ? -1 : 0
    end += c === '\\' ? 1 : 0
  }
  const closes = mark === '$$' ? src.startsWith(mark, end) : !/\s/.test(src[end - 1]!)
  if (end >= most || depth < 0 || end === from || !closes) {
    return false
  }
  if (!silent) {
    const formula = src.slice(from, end)
    const isPrice = looksLikeCurrency(formula)
    state.push(isPrice ? 'text' : 'math_inline', '', 0).content = isPrice ? `$${formula}$` : latexToUnicode(formula)
  }
  state.pos = end + mark.length
  return true
})

/** Notes which pieces of code have their end. */
function findEnds(tokens: Token[], src: string): void {
  const fences = tokens.filter((token) => token.type === 'fence' && token.map)
  const lines = fences.length ? src.split('\n') : []
  for (const token of fences) {
    const [from, to] = token.map!
    token.meta = { closed: to - 1 > from && /^[ \t>]*(`{3,}|~{3,})\s*$/.test(lines[to - 1] ?? '') }
  }
}

// Tasks, and quotes that are notes, as GitHub has them.
answers.core.ruler.before('inline', 'notes', (state) => {
  const { tokens } = state
  findEnds(tokens, state.src)
  tokens.forEach((token, at) => {
    const inline = tokens[at + 2]
    if (inline?.type !== 'inline') {
      return
    }
    if (token.type === 'list_item_open') {
      const [mark, done] = /^\[([ xX])\]\s/.exec(inline.content) ?? []
      if (mark) {
        token.meta = { done: done !== ' ' }
        inline.content = inline.content.slice(mark.length)
      }
    } else if (token.type === 'blockquote_open') {
      const [mark, name] = /^\[!(note|tip|important|warning|caution)\][ \t]*(?:\n|$)/i.exec(inline.content) ?? []
      if (mark) {
        token.type = 'callout_open'
        const text = new state.Token('text', '', 0)
        text.content = mark.trim().toUpperCase()
        const written = new state.Token('inline', '', 0)
        written.children = [text]
        token.meta = { callout: calloutOf(name!), written }
        inline.content = inline.content.slice(mark.length)
      }
    }
  })
})

/** Stands for a `<` that begins no tag, while words of HTML are read as Markdown. */
const LESS = '\u{10FE3C}'

/** What a mark of `readReply` stands for, in every second part. */
const cutMarks = (text: string): string[] => text.split(MARK)

/** Puts back what was written, for code. */
const withSources = (text: string, pieces: Piece[]): string =>
  cutMarks(text)
    .map((part, at) => (at % 2 ? (pieces[Number(part)]?.source ?? '') : part))
    .join('')
    .replaceAll(LESS, '<')

const isLine = ({ type }: Token): boolean => type === 'softbreak' || type === 'hardbreak'

/** Takes the tags out of a line. One without its other half stays as it was written, but for the
 * last ones of an answer: `goesOn` tells that theirs may still come. */
function withoutTags(line: Token[], goesOn: boolean): Token[] {
  const read = line.map((token) => (token.type === 'html_inline' ? readTag(token.content)?.tag : undefined))
  const open: number[] = []
  const lone = new Set<number>()
  read.forEach((tag, at) => {
    if (!tag || tag.single) {
      return
    }
    if (!tag.closes) {
      open.push(at)
      return
    }
    const begun = open.findLastIndex((other) => read[other]!.name === tag.name)
    if (begun >= 0) {
      open.splice(begun, 1)
    } else {
      lone.add(at)
    }
  })
  if (!goesOn) {
    open.forEach((at) => lone.add(at))
  }
  const tags: { name: string; href: string }[] = []
  let names: string[] = []
  return line.flatMap((token, at) => {
    const tag = lone.has(at) ? undefined : read[at]
    if (tag?.name === 'br') {
      token.type = 'hardbreak'
      return [token]
    }
    if (tag) {
      if (tag.single) {
        return []
      }
      if (tag.closes) {
        tags.splice(tags.findLastIndex(({ name }) => name === tag.name), 1)
        names = [...new Set(tags.map(({ name }) => name))]
      } else {
        tags.push(tag)
        names = names.includes(tag.name) ? names : [...names, tag.name]
      }
      return []
    }
    if (token.type === 'html_inline') {
      if (token.content.startsWith('<!--')) {
        return []
      }
      token.type = 'text'
    }
    const before = line[at - 1]
    if (token.type === 'softbreak' && before?.type === 'hardbreak') {
      return []
    }
    if (tags.length && (token.type === 'text' || token.type === 'code_inline')) {
      if (names.some((name) => ['kbd', 'code', 'samp', 'tt'].includes(name))) {
        token.type = 'code_inline'
      } else if (names.includes('sup')) {
        token.content = script(token.content, '^')
      } else if (names.includes('sub')) {
        token.content = script(token.content, '_')
      }
      token.meta = { tags: names, href: tags.findLast(({ href }) => href)?.href }
    }
    return [token]
  })
}

// Puts the blocks and formulas back where their marks are, and reads what HTML there is.
answers.core.ruler.push('pieces', (state) => {
  const { pieces = [], names }: Env = state.env
  const make = (type: string, nesting: -1 | 0 | 1, given: Partial<Token> = {}): Token =>
    Object.assign(new state.Token(type, '', nesting), given)
  const paragraph = (children: Token[]): Token[] => [
    make('paragraph_open', 1),
    make('inline', 0, { children }),
    make('paragraph_close', -1)
  ]
  const parse = (text: string, of: Piece[]): Token[] => answers.parse(text, { names, pieces: of })

  const blocksOf = ({ what, source }: Piece): Token[] => {
    if (what.kind !== 'block') {
      return [make('math_block', 0, { content: what.formula, meta: { closed: what.closed } })]
    }
    const said = readLine(what.title)
    const first = parse(said.text, said.pieces)
    const plain = make('inline', 0, { children: [make('text', 0, { content: what.title })] })
    const title = !what.title ? undefined : first[0]?.type === 'paragraph_open' ? first[1]! : plain
    const inner = parse(what.inner.text, what.inner.pieces)
    if (what.callout) {
      const content = source.split('\n', 1)[0]!.replace(/^[^:]*/, '')
      const written = make('inline', 0, { children: [make('text', 0, { content })] })
      return [
        make('callout_open', 1, { meta: { callout: what.callout, title, written } }),
        ...inner,
        make('callout_close', -1)
      ]
    }
    const bold = title && [make('strong_open', 1), ...(title.children ?? []), make('strong_close', -1)]
    return [...(bold ? paragraph(bold) : []), ...inner]
  }

  /** A line, cut where a block stands in it. */
  const cut = (line: Token[], isCell: boolean): (Token[] | Piece)[] => {
    const parts: (Token[] | Piece)[] = [[]]
    for (const token of line) {
      const texts = token.type === 'text' ? cutMarks(token.content) : []
      if (texts.length < 2) {
        if (token.type === 'code_inline' || token.type === 'image' || token.type === 'text') {
          token.content = withSources(token.content, pieces)
        }
        ;(parts.at(-1) as Token[]).push(token)
        continue
      }
      texts.forEach((text, at) => {
        const piece = at % 2 ? pieces[Number(text)] : undefined
        const last = parts.at(-1) as Token[]
        if (!piece) {
          const content = at % 2 ? '' : text.replaceAll(LESS, '<')
          last.push(...(content ? [make('text', 0, { content, meta: token.meta })] : []))
        } else if (piece.what.kind === 'inline' || (isCell && piece.what.kind === 'math')) {
          last.push(make('math_inline', 0, { content: latexToUnicode(piece.what.formula) }))
        } else if (isCell) {
          last.push(make('text', 0, { content: piece.source }))
        } else {
          parts.push(piece, [])
        }
      })
    }
    return parts
  }

  const notes: number[] = []
  state.tokens = state.tokens.flatMap((token, at, all) => {
    if (token.type === 'callout_open') {
      notes.push(token.level)
    } else if (token.type === 'blockquote_close' && notes.at(-1) === token.level) {
      notes.pop()
      token.type = 'callout_close'
    } else if (token.type === 'fence' || token.type === 'code_block') {
      token.content = withSources(token.content, pieces)
    } else if (token.type === 'html_block') {
      return readHtmlBlock(token.content).flatMap((part) => {
        if (typeof part === 'string') {
          // Meant as Markdown, though right below a tag it is none.
          return parse(part.trim().replaceAll('<', LESS), pieces)
        }
        const children: Token[] = []
        putEmbed(part, (...of) => children[children.push(new state.Token(...of)) - 1]!)
        return paragraph(children)
      })
    } else if (token.type === 'inline') {
      const isCell = /^t[dh]_close$/.test(all[at + 1]?.type ?? '')
      const isLast = !isCell && all.slice(at + 1).every((next) => next.nesting < 0)
      const parts = cut(withoutTags(token.children ?? [], isLast), isCell)
      if (parts.length === 1) {
        token.children = parts[0] as Token[]
        return [token]
      }
      const [begin, end] = [all[at - 1]!, all[at + 1]!]
      const pass = parts.flatMap((part) => {
        if (!Array.isArray(part)) {
          return [end, ...blocksOf(part), begin]
        }
        while (part[0] && isLine(part[0])) {
          part.shift()
        }
        while (part.length && isLine(part.at(-1)!)) {
          part.pop()
        }
        return [make('inline', 0, { children: part })]
      })
      return pass
    }
    return [token]
  })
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
        part.meta = token.meta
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

for (const parser of [answers, letters]) {
  // Of which a list takes two, and all below an item that is indented deeper than it must.
  parser.set({ maxNesting: 250 } as Parameters<MarkdownIt['set']>[0])
  parser.core.ruler.before('normalize', 'deepest', (state) => {
    state.src = withoutDeepest(state.src)
  })
}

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
  findEnds(state.tokens, state.src)
  for (const token of state.tokens) {
    if (token.type === 'list_item_open' && token.info) {
      token.meta = token.info + token.markup
    }
  }
})

/** How many quotes, lists, their items and callouts may be in each other. Each more is another view
 * around what is in it. What is deeper shows without a frame of its own, as on the desktop. */
const DEEPEST = 16
const FRAME = /^(blockquote|callout|bullet_list|ordered_list|list_item)_open$/

/** What of a frame that is left out is no mark, but says something. */
function saidBy(token: Token): Token[] {
  const { title, written } = metaOf(token)
  return title ? [title] : written ? [written] : []
}

/** Puts what lies between an opening and a closing token inside the first. */
function nest(tokens: Token[]): Node[] {
  const root: Node[] = []
  const open: Node[][] = [root]
  // How much each that is open adds to the depth, or nothing if it is left out.
  const frames: (number | undefined)[] = []
  let depth = 0
  let number = ''
  for (const token of tokens) {
    if (token.nesting < 0) {
      const added = frames.pop()
      if (added !== undefined) {
        open.pop()
        depth -= added
      }
      continue
    }
    const isFrame = token.nesting > 0 && FRAME.test(token.type)
    // A list is nothing without its items.
    const room = token.type.endsWith('_list_open') ? 2 : token.type === 'list_item_open' ? 0 : 1
    const isOver = frames.includes(undefined) || depth + room > DEEPEST
    if (isFrame && isOver) {
      frames.push(undefined)
      number = token.type === 'list_item_open' && token.info ? `${token.info}${token.markup} ` : ''
      open.at(-1)?.push(...saidBy(token).map((said) => ({ token: said, children: [] })))
      continue
    }
    const first = token.type === 'inline' ? token.children?.[0] : undefined
    if (number && first) {
      first.content = first.type === 'text' ? number + first.content : first.content
      number = ''
    }
    const node: Node = { token, children: [] }
    open.at(-1)?.push(node)
    if (token.nesting > 0) {
      const added = isFrame ? 1 : 0
      frames.push(added)
      depth += added
      open.push(node.children)
    }
  }
  return root
}

export const inlineOf = (node: Node | undefined): Node[] => nest(node?.token.children ?? [])

export const words = (nodes: Node[]): string =>
  nodes.map((node) => node.token.content + words(node.children)).join('')

/** Without the paragraphs that only held what stands apart now. */
const filled = (nodes: Node[]): Node[] =>
  nodes.flatMap((node) => {
    const children = filled(node.children)
    const isEmpty = /^(paragraph|heading)_open$/.test(node.token.type) && !children[0]?.token.children?.length
    return isEmpty ? [] : [{ ...node, children }]
  })

export function readAnswer(text: string, names?: string[]): Node[] {
  const reply = readReply(text)
  return filled(nest(answers.parse(reply.text, { names, pieces: reply.pieces })))
}
export const readLetter = (text: string): Node[] => nest(letters.parse(text, {}))

/** Whether it has no Markdown in it, so that it is best shown as it is. */
export const isPlain = (nodes: Node[]): boolean =>
  nodes.every(
    ({ token, children }) =>
      token.type === 'paragraph_open' &&
      !!children[0]?.token.children?.every((part) => part.type === 'text' || isLine(part))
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
    .map(({ token, children }) => (isLine(token) ? '\n' : token.type === 'image' ? '' : token.content + linesIn(children)))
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
        return sum + rows((token.children ?? []).map((part) => (isLine(part) ? '\n' : part.content)).join(''), scale)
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

/** How wide the columns of a table are that ask for `asks`, in the `room` there is. They take all of it.
 * If they need more, the widest give way first, down to one width they share. None gets narrower than
 * its `least`: then they are wider than the room. */
export function columnsIn(room: number, asks: number[], least: number[]): number[] {
  const sum = (widths: number[]): number => widths.reduce((all, width) => all + width, 0)
  const spread = room / sum(asks)
  if (spread >= 1) {
    return asks.map((ask) => ask * spread)
  }
  const upTo = (most: number): number[] => asks.map((ask, at) => Math.min(ask, Math.max(least[at]!, most)))
  let [fits, most] = [0, room]
  for (let n = 0; n < 12; n++) {
    const half = (fits + most) / 2
    if (sum(upTo(half)) <= room) {
      fits = half
    } else {
      most = half
    }
  }
  return upTo(fits)
}
