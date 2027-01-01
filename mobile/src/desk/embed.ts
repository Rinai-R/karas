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

/** Whether a text breaks off within a tag at `at` that would embed something. */
function breaksEmbed(text: string, at: number): boolean {
  const start = text.slice(at, at + 8).toLowerCase()
  const begins = /^<[a-z]+$/.test(start) && ['<img', '<iframe'].some((tag) => tag.startsWith(start))
  return (at + start.length === text.length && begins) || (TAG.test(start) && endOf(text, at) < 0)
}

/** Whether it does within any tag at `at`. One that embeds nothing can only be the last. */
const breaksTag = (text: string, at: number): boolean =>
  breaksEmbed(text, at) || (at === text.lastIndexOf('<') && isUnfinishedTag(text.slice(at)))

function firstTag(text: string, is: (text: string, at: number) => boolean): number {
  let at = text.indexOf('<')
  while (at >= 0 && !is(text, at)) {
    at = text.indexOf('<', at + 1)
  }
  return at
}

/** Where a text breaks off within a tag that would embed something, or -1. */
export const brokenEmbed = (text: string): number => firstTag(text, breaksEmbed)

/** The tags an answer may have. Any other, such as `<name>`, is something it says. */
const TAGS = (
  'a abbr address article aside b bdi bdo big blockquote body br button caption center cite code col colgroup dd del ' +
  'details dfn div dl dt em fieldset figcaption figure font footer form h1 h2 h3 h4 h5 h6 head header hr html i ins ' +
  'kbd label li main mark nav ol p picture pre q s samp section small source span strike strong style sub summary sup ' +
  'table tbody td tfoot th thead tr tt u ul'
).split(' ')
const known = (name: string): boolean => name === 'iframe' || TAGS.includes(name)

/** A tag that only changes how words look, or where they are. */
export type Tag = { name: string; closes: boolean; single: boolean; href: string }

/** Reads the tag that starts at `from`, and tells where it ends. */
export function readTag(text: string, from = 0): { tag: Tag; end: number } | undefined {
  const start = /<(\/?)([A-Za-z0-9]+)(?=[\s/>])/y
  start.lastIndex = from
  const [whole, slash, written] = start.exec(text) ?? []
  const name = written?.toLowerCase() ?? ''
  const end = !whole || !known(name) ? -1 : endOf(text, from)
  // Written wrongly, but still no words.
  const last = end < 0 && whole && known(name) ? text.indexOf('>', from) + 1 : end
  if (last <= 0) {
    return undefined
  }
  const said = text.slice(from + whole!.length, last - 1)
  const href = name === 'a' ? [...said.matchAll(ATTRIBUTE)].find(([, key]) => key!.toLowerCase() === 'href') : undefined
  const single = said.endsWith('/') || ['br', 'col', 'hr', 'iframe', 'source'].includes(name)
  const url = plain(href?.[2] ?? href?.[3] ?? href?.[4] ?? '').trim()
  return { tag: { name, closes: !!slash, single, href: url }, end: last }
}

/** Whether a text ends within the tag that `text` starts with. `a <b` may as well be a comparison. */
export function isUnfinishedTag(text: string): boolean {
  const [, slash, written, rest] = /^<(\/?)([A-Za-z0-9]*)([^]*)$/.exec(text) ?? []
  if (written === undefined) {
    return false
  }
  const name = written.toLowerCase()
  if (!rest) {
    return (!!slash || name.length > 1) && TAGS.some((tag) => tag.startsWith(name))
  }
  const said = rest.trim()
  return known(name) && /^\s/.test(rest) && !/[<>]/.test(rest) && (said.includes('=') || !/\s/.test(said))
}

/** Where a text breaks off within a tag, or -1. */
export const brokenTag = (text: string): number => firstTag(text, breaksTag)

/** Those within words. All others part what is before them from what is after. */
const WITHIN = (
  'abbr b bdi bdo big button cite code del dfn em font i iframe ins kbd label mark picture q s samp small source span ' +
  'strike strong sub sup tt u'
).split(' ')

/** What a block of HTML shows, without its other tags. Words are Markdown, and what `<` is still in
 * them is no tag. */
export function readHtmlBlock(html: string): (string | Embed)[] {
  const parts: (string | Embed)[] = []
  const links: string[] = []
  let words = ''
  let at = 0
  for (let next = html.indexOf('<'); next >= 0; next = html.indexOf('<', at)) {
    words += html.slice(at, next)
    at = next
    if (html.startsWith('<!--', at)) {
      const end = html.indexOf('-->', at)
      at = end < 0 ? html.length : end + 3
      continue
    }
    const read = readEmbed(html, at)
    if (read) {
      parts.push(words, read.embed)
      words = ''
      at = read.end
      continue
    }
    if (breaksTag(html, at)) {
      at = html.length
      break
    }
    const found = readTag(html, at)
    if (!found) {
      words += '<'
      at++
      continue
    }
    const { name, closes, href } = found.tag
    at = found.end
    if (name === 'pre' || name === 'style') {
      // Its lines count as they are.
      words += closes ? '\n~~~\n\n' : '\n\n~~~\n'
    } else if (name === 'a') {
      if (!closes) {
        words += href ? '[' : ''
        links.push(href)
      } else {
        const url = links.pop()
        words += url ? `](${url.replaceAll(' ', '%20').replaceAll('(', '%28').replaceAll(')', '%29')})` : ''
      }
    } else if (!WITHIN.includes(name)) {
      words +=
        name === 'br' ? '  \n'
        : name === 'li' && !closes ? '\n- '
        : name === 'hr' ? '\n\n---\n\n'
        : name === 'td' || name === 'th' ? ' '
        : '\n\n'
      // Indented as HTML is, it would be code.
      at += /^\s*/.exec(html.slice(at))![0].length
    }
  }
  parts.push(words + html.slice(at))
  return parts
}

/** What stands for a picture in a text, for finding what the computer told of it. As `short` in
 * karas-core's `pictures.rs`: the text is here, so a picture within it isn't sent once more. */
export function keyOf(src: string, normal: (url: string) => string): string {
  if (src.startsWith('data#')) {
    return src
  }
  return src.startsWith('data:') ? `data#${src.length}:${src.slice(0, 64)}:${src.slice(-96)}` : normal(src)
}
