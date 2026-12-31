/** What HTML puts into a message, read as karas-core's `embed.rs` does. */

export type Embed =
  | { kind: 'image'; src: string; alt: string; width: string }
  | { kind: 'page'; url: string; title: string }

const TAG = /^<(img|iframe)(?=[\s/>]|$)/i
const ATTRIBUTE = /([\w:.@-]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/g
const ENTITIES: [RegExp, string][] = [
  [/&quot;/g, '"'],
  [/&(?:#39|apos);/g, "'"],
  [/&lt;/g, '<'],
  [/&gt;/g, '>'],
  [/&amp;/g, '&']
]
const plain = (text: string): string => ENTITIES.reduce((all, [from, to]) => all.replace(from, to), text)

/** Where the tag ends that starts at `from`, or -1. A `>` within quotes doesn't end it. */
function endOf(text: string, from: number): number {
  const mark = /["'>]/g
  mark.lastIndex = from
  for (let found = mark.exec(text); found; found = mark.exec(text)) {
    if (found[0] === '>') {
      return found.index + 1
    }
    const close = text.indexOf(found[0], found.index + 1)
    if (close < 0) {
      return -1
    }
    mark.lastIndex = close + 1
  }
  return -1
}

/** The `<img>` or `<iframe>` that starts at `from`, and where it ends. */
export function readEmbed(text: string, from = 0): { embed: Embed; end: number } | undefined {
  const name = TAG.exec(text.slice(from, from + 8))?.[1]?.toLowerCase()
  const end = name ? endOf(text, from) : -1
  if (!name || end < 0) {
    return undefined
  }
  const said = new Map<string, string>()
  for (const [, key, ...values] of text.slice(from + 1 + name.length, end - 1).matchAll(ATTRIBUTE)) {
    const at = key!.toLowerCase()
    if (!said.has(at)) {
      said.set(at, plain(values.find((value) => value !== undefined) ?? ''))
    }
  }
  const of = (key: string): string => said.get(key)?.trim() ?? ''
  const embed: Embed =
    name === 'img'
      ? { kind: 'image', src: of('src'), alt: of('alt') || of('title'), width: of('width') }
      : { kind: 'page', url: of('src'), title: of('title') || of('src') }
  return { embed, end }
}

/** The tags that `text` starts with, if nothing else is on their lines, and where they end. As
 * `embeds_alone` in karas-core. */
export function embedsAlone(text: string): { embeds: Embed[]; end: number } | undefined {
  const embeds: Embed[] = []
  let at = 0
  while (at < text.length && text[at] !== '\n' && text[at] !== '\r') {
    const read = readEmbed(text, at)
    if (!read || !(read.embed.kind === 'image' ? read.embed.src : read.embed.url)) {
      return undefined
    }
    embeds.push(read.embed)
    const gap = read.embed.kind === 'page' ? /(?:<\/iframe>)?[ \t]*/y : /[ \t]*/y
    gap.lastIndex = read.end
    gap.exec(text)
    at = gap.lastIndex
  }
  return embeds.length ? { embeds, end: at } : undefined
}

/** Where a text breaks off within such a tag, or -1. */
export function brokenEmbed(text: string): number {
  for (let at = text.indexOf('<'); at >= 0; at = text.indexOf('<', at + 1)) {
    const start = text.slice(at, at + 8).toLowerCase()
    const begins = /^<[a-z]+$/.test(start) && ['<img', '<iframe'].some((tag) => tag.startsWith(start))
    if (at + start.length === text.length && begins) {
      return at
    }
    if (TAG.test(start) && endOf(text, at) < 0) {
      return at
    }
  }
  return -1
}

/** What stands for a picture in a text, for finding what the computer told of it. As `short` in
 * karas-core's `pictures.rs`: the text is here, so a picture within it isn't sent once more. */
export function keyOf(src: string, normal: (url: string) => string): string {
  if (src.startsWith('data#')) {
    return src
  }
  return src.startsWith('data:') ? `data#${src.length}:${src.slice(0, 64)}:${src.slice(-96)}` : normal(src)
}
