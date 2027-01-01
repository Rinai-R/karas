import { brokenTag } from './embed'
import { brokenOff } from './reply'

/** How far behind what has arrived the text may be, in seconds, and how fast it goes at least while
 * any is waiting, in characters a second. */
const BEHIND = 0.8
const SLOWEST = 28
/** How quickly the pace changes, in seconds. */
const EASE = 0.4

export type Pace = { shown: number; speed: number }

/** Text comes in lumps. This lets it out evenly: how much of `there` characters is shown `seconds`
 * later. */
export function onward({ shown, speed }: Pace, there: number, seconds: number): Pace {
  if (shown >= there) {
    return { shown: there, speed }
  }
  const wanted = Math.max(SLOWEST, (there - shown) / BEHIND)
  const next = speed + (wanted - speed) * Math.min(1, seconds / EASE)
  return { shown: Math.min(there, shown + Math.max(SLOWEST, next) * seconds), speed: next }
}

/** The first characters of a text, without cutting one in two. */
export function firstOf(text: string, count: number): string {
  const end = Math.floor(count)
  const code = text.charCodeAt(end - 1)
  return text.slice(0, code >= 0xd800 && code < 0xdc00 ? end - 1 : end)
}

const isOdd = (text: string, mark: RegExp): boolean => (text.match(mark)?.length ?? 0) % 2 === 1

/** Where the last part begins that may still change. What is before it is drawn only once. */
export function settledTo(text: string): number {
  // Within code, a formula or a block none begins.
  const starts = new Set(brokenOff(text).starts)
  for (let at = text.lastIndexOf('\n\n'); at > 0; at = text.lastIndexOf('\n\n', at - 1)) {
    // Items of a list belong together, as does what is inside of one.
    const gap = /^\n+(?!\s|[>|]|[-*+](?: |$)|\d+(?:[.)]|$))(?=.)/.exec(text.slice(at))
    if (gap && starts.has(at + gap[0].length)) {
      return at + 2
    }
  }
  return 0
}

/** Ends what the text broke off in, so that its marks aren't seen before they mean something. */
export function mend(text: string): string {
  if (brokenOff(text).within) {
    return text
  }
  const from = text.lastIndexOf('\n\n') + 1
  let last = text.slice(from)
  // A table is one from its second line on.
  if (/^\n*\|[^\n]*(\n[|\s:-]*)?$/.test(last)) {
    return text.slice(0, from)
  }
  // A tag comes as a whole.
  const tag = brokenTag(last)
  if (tag >= 0 && !isOdd(last.slice(0, tag), /`/g)) {
    last = last.slice(0, tag).trimEnd()
  }
  last = last.replace(/\s*!\[[^\][]*(\]\([^)\s]*|\])?$/, '')
  // The address of a link. A `[!` begins a note.
  last = last.replace(/!?\[(?!!)([^\][]*)(\]\([^)\s]*|\])?$/, '$1')
  // One that just began means nothing yet, and any other gets its second half.
  if (isOdd(last, /`/g)) {
    last = last.replace(/`$/, '')
    last = isOdd(last, /`/g) ? `${last}\`` : last
  }
  const bold = (): boolean => isOdd(last.replace(/`[^`\n]*`/g, ''), /\*\*/g)
  if (bold()) {
    last = last.replace(/\s*\*+$/, '')
    last = bold() ? `${last.trimEnd()}**` : last
  }
  return text.slice(0, from) + last
}
