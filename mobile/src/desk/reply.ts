/** Takes out of an answer what Markdown would garble: formulas and the blocks between lines of
 * `:::`. Each leaves a mark behind, so that it stays in the list or the quote it is in. As
 * karas-gpui's `reply.rs`, and tested with the same cases. */

/** On both sides of the number of a piece. Nothing people type. */
export const MARK = '\u{10FFF0}'

export type Callout = 'note' | 'tip' | 'important' | 'warning' | 'caution' | 'insight'

const CALLOUTS: Record<string, Callout> = {
  note: 'note',
  info: 'note',
  tip: 'tip',
  important: 'important',
  warning: 'warning',
  caution: 'caution',
  danger: 'caution',
  insight: 'insight'
}

export function calloutOf(name: string): Callout | undefined {
  const key = name.toLowerCase()
  return Object.hasOwn(CALLOUTS, key) ? CALLOUTS[key] : undefined
}

/** An answer as Markdown, with the marks of its `pieces`. */
export type Reply = { text: string; pieces: Piece[] }

export type Piece = {
  /** As it was written, for where it turns out to be code. */
  source: string
  what:
    | { kind: 'inline' | 'math'; formula: string; closed: boolean }
    | { kind: 'block'; callout: Callout | undefined; title: string; inner: Reply }
}

/** A block that is open, and what its lines begin with. */
type Open = { colons: number; quotes: number; margin: number }

/** What a text that may still be written ends in, and where nothing is open. */
export type Broken = { within?: 'code' | 'formula'; starts: number[] }

/** Display formulas are between these. One that is written in a line with words is inline. */
const MATH: [string, string][] = [
  ['$$', '$$'],
  ['\\[', '\\]']
]

/** The part of a line after the marks of the list items it begins. */
const afterListMarks = (line: string): string => line.replace(/^(?:(?:[-*+]|\d+[.)])[ \t]+)+/, '')

const isClosingFence = (line: string, mark: string, length: number): boolean => {
  const end = line.trimEnd()
  return end.length >= length && [...end].every((c) => c === mark)
}

const closingColons = (body: string): number => (/^:{3,}$/.test(body) ? body.length : 0)

/** The colons, the name and the title a block begins with. */
function opening(body: string): { colons: number; name: string; title: string } | undefined {
  const [, colons, name, rest] = /^(:{3,})\s*([A-Za-z0-9-]*)(.*)$/s.exec(body) ?? []
  // Anything else after the colons is text.
  const isName = !!name && (!!calloutOf(name) || /^[a-z][a-z0-9-]*$/.test(name))
  if (!colons || !isName || !/^(?:$|[ \t[{])/.test(rest!)) {
    return undefined
  }
  const title = rest!.trim()
  return { colons: colons.length, name, title: /^\[.*\]$/s.exec(title) ? title.slice(1, -1) : title }
}

/** Whether the last line of an answer is a mark of which the rest isn't written yet. */
const isBegun = (body: string, quotes: number): boolean =>
  [':', '::', '$', '\\'].includes(body) || (quotes > 0 && body.startsWith('[!') && !body.includes(']'))

/** The line without what the blocks around it put before it, or nothing if the quote they are in is
 * over. */
function inside(line: string, open: Open[]): string | undefined {
  for (const { quotes, margin } of open) {
    for (let n = 0; n < quotes; n++) {
      const quoted = /^\s*> ?/.exec(line)
      if (!quoted) {
        return undefined
      }
      line = line.slice(quoted[0].length)
    }
    line = line.slice(Math.min(margin, /^[ \t]*/.exec(line)![0].length))
  }
  return line
}

/** Takes the formulas in `\(…\)` out of a line. */
function inlineMath(line: string, put: (source: string, what: Piece['what']) => string): string {
  let out = ''
  let from = 0
  const mark = /[`\\\]]/g
  for (let found = mark.exec(line); found; found = mark.exec(line)) {
    const at = found.index
    const rest = line.slice(at)
    const formula = /^\\\((.*?)\\\)/s.exec(rest)
    let length = rest[0] === '\\' ? 1 + (rest.codePointAt(1)! > 0xffff ? 2 : Math.min(1, rest.length - 1)) : 1
    if (rest[0] === '`') {
      const ticks = /^`+/.exec(rest)![0].length
      const end = rest.indexOf('`'.repeat(ticks), ticks)
      length = end < 0 ? ticks : end + ticks
    } else if (rest.startsWith('](')) {
      // It may have such brackets of its own.
      length = /^\]\(\S*/.exec(rest)![0].length
    } else if (formula?.[1]!.trim()) {
      out += line.slice(from, at) + put(formula[0], { kind: 'inline', formula: formula[1]!.trim(), closed: true })
      length = formula[0].length
      from = at + length
    }
    mark.lastIndex = at + length
  }
  return out + line.slice(from)
}

/** How many blocks may be in each other. Each more takes some of the stack wherever it is read or
 * drawn, and a log may have thousands that never end. What begins within so many, and its end, stay
 * as they were written. */
const DEEPEST = 8

class Reader {
  private at = 0
  /** The colons of those that are open within the deepest block. */
  private over: number[] = []
  readonly broken: Broken = { starts: [] }

  constructor(
    private readonly lines: string[],
    private readonly offsets: number[]
  ) {}

  private next(open: Open[]): string | undefined {
    const line = this.at < this.lines.length ? inside(this.lines[this.at]!, open) : undefined
    this.at += line === undefined ? 0 : 1
    return line
  }

  /** Which of the open blocks so many colons end, or -1. Those in `over` follow the ones in `open`. */
  private ends(open: Open[], colons: number): number {
    const last = (is: (colons: number) => boolean): number => {
      const over = this.over.findLastIndex(is)
      return over >= 0 ? open.length + over : open.findLastIndex((block) => is(block.colons))
    }
    const exactly = last((other) => other === colons)
    return exactly >= 0 ? exactly : last((other) => other < colons)
  }

  /** Reads up to the end of the last block that is open, or of the answer. */
  read(open: Open[] = []): Reply {
    const pieces: Piece[] = []
    let text = ''
    const say = (line: string): void => {
      text += text ? `\n${line}` : line
    }
    const piece = (source: string, what: Piece['what']): string => {
      pieces.push({ source, what })
      return `${MARK}${pieces.length - 1}${MARK}`
    }
    let fence: { mark: string; length: number } | undefined
    // Where the text of the list items begins that the line may belong to.
    let items: number[] = []
    let afterBlank = true
    let indentedCode = false
    for (let line = this.next(open); line !== undefined; line = this.next(open)) {
      const from = this.at - 1
      const unquoted = line.replace(/^[ \t>]+/, '')
      if (fence) {
        say(line)
        fence = isClosingFence(unquoted, fence.mark, fence.length) ? undefined : fence
        continue
      }
      if (!open.length) {
        this.broken.starts.push(this.offsets[from]!)
      }
      const words = afterListMarks(unquoted)
      const prefix = line.slice(0, line.length - words.length)
      const body = words.trimEnd()
      if (!body) {
        afterBlank = true
        say(line)
        continue
      }
      const beginsItem = body.length < unquoted.trimEnd().length
      const quotes = prefix.split('>').length - 1
      const indent = /^[ \t]*/.exec(prefix)![0].length
      if (beginsItem) {
        items = items.filter((at) => at <= indent)
      } else if (afterBlank && !indent) {
        items = []
      }
      const item = items.findLast((at) => at <= indent) ?? items[0] ?? 0
      indentedCode = !beginsItem && indent >= item + 4 && (afterBlank || indentedCode)
      afterBlank = false
      if (beginsItem && !quotes) {
        items.push(prefix.length)
      }

      /** Leaves the mark of a piece that began in this line. */
      const put = (what: Piece['what']): void => {
        const mark = piece(this.lines.slice(from, this.at).join('\n'), what)
        if (/[^ \t]/.test(prefix)) {
          return say(prefix + mark)
        }
        // Apart from the text around it, which may be a table, yet in the item it is in.
        say('')
        say(' '.repeat(item) + mark)
        // What is indented too little for the item only belongs to it right below.
        if (prefix.length >= item) {
          say('')
        }
      }

      const [, ticks, info] = /^(`{3,}|~{3,})(.*)$/s.exec(body) ?? []
      if (ticks && !(ticks[0] === '`' && info!.includes('`'))) {
        fence = { mark: ticks[0]!, length: ticks.length }
        say(line)
        continue
      }
      const math = this.formula(body, open)
      if (math) {
        put({ kind: 'math', ...math })
        continue
      }
      if (indentedCode) {
        say(line)
        continue
      }
      const colons = beginsItem ? 0 : closingColons(body)
      if (colons) {
        const ended = this.ends(open, colons)
        if (ended < 0) {
          say('')
          continue
        }
        if (ended >= open.length) {
          this.over.length = ended - open.length
          say(line)
          continue
        }
        // It may end one around this one, which was never closed itself.
        this.at -= ended + 1 === open.length ? 0 : 1
        return { text, pieces }
      }
      const block = opening(body)
      if (block) {
        const closed = /^(.*?)\s*:{3,}$/s.exec(block.title)
        if (open.length < DEEPEST) {
          let inner: Reply = { text: '', pieces: [] }
          if (!closed) {
            const quoted = prefix.lastIndexOf('>')
            const margin = quoted < 0 ? prefix.length : Math.max(0, prefix.length - quoted - 2)
            open.push({ colons: block.colons, quotes, margin })
            inner = this.read(open)
            open.pop()
            this.over = []
          }
          put({ kind: 'block', callout: calloutOf(block.name), title: closed?.[1] ?? block.title, inner })
          continue
        }
        if (!closed) {
          this.over.push(block.colons)
        }
      }
      if (this.at === this.lines.length && isBegun(body, quotes)) {
        continue
      }
      say(inlineMath(line, piece))
    }
    if (fence && this.at === this.lines.length) {
      this.broken.within = 'code'
    }
    return { text, pieces }
  }

  /** The formula that begins in a line, which may take the lines below, too. */
  private formula(body: string, open: Open[]): { formula: string; closed: boolean } | undefined {
    const [begin, end] = MATH.find(([mark]) => body.startsWith(mark)) ?? []
    if (!begin || !end) {
      return undefined
    }
    const first = body.slice(begin.length)
    const at = first.indexOf(end)
    if (at >= 0) {
      const formula = first.slice(0, at).trim()
      return at + end.length === first.length && formula ? { formula, closed: true } : undefined
    }
    if (first && !this.goesOn(first, end, open)) {
      return undefined
    }
    const lines = [first]
    let closed = false
    let ended = false
    for (let line = this.next(open); line !== undefined; line = this.next(open)) {
      const text = line.replace(/^[ \t>]+/, '').trimEnd()
      const colons = closingColons(text)
      if (colons && this.ends(open, colons) >= 0) {
        this.at--
        ended = true
        break
      }
      if (text.endsWith(end)) {
        lines.push(text.slice(0, -end.length))
        closed = true
        break
      }
      lines.push(/^\s*>/.test(line) ? text : line)
    }
    if (!closed && !ended && this.at === this.lines.length) {
      this.broken.within = 'formula'
    }
    const formula = lines.join('\n')
    // While it is written, half of its end may be there.
    return { formula: (!closed && formula.endsWith(end[0]!) ? formula.slice(0, -1) : formula).trim(), closed }
  }

  /** Whether what follows the mark in its line is a formula, as `$$ is the process` isn't. */
  private goesOn(first: string, end: string, open: Open[]): boolean {
    for (const line of this.lines.slice(this.at)) {
      const text = (inside(line, open) ?? '').trim()
      if (!text || text.endsWith(end)) {
        return !!text
      }
    }
    // It is still written.
    return !/^\s/.test(first) || end !== '$$'
  }
}

function readerOf(text: string): Reader {
  const offsets: number[] = []
  let at = 0
  const lines = text.split('\n').map((line) => {
    offsets.push(at)
    at += line.length + 1
    return line.replace(/\r$/, '')
  })
  return new Reader(lines, offsets)
}

export const readReply = (text: string): Reply => readerOf(text).read()

/** Reads a title, in which nothing begins a block. */
export function readLine(line: string): Reply {
  const pieces: Piece[] = []
  const text = inlineMath(line, (source, what) => `${MARK}${pieces.push({ source, what }) - 1}${MARK}`)
  return { text, pieces }
}

export function brokenOff(text: string): Broken {
  const reader = readerOf(text)
  reader.read()
  return reader.broken
}
