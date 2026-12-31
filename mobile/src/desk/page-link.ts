/** Something in a conversation or typed by hand that is a page of the computer. */
export type PageLink =
  /** `host` is how it is called, as pages may tell `localhost` from `127.0.0.1`. */
  | { port: number; host: string; path: string }
  /** `after` is what follows the file in the address: `?a=b#c`. */
  | { file: string; after: string }

const HERE = /^(?:http:\/\/)?(localhost|(?:[\w-]+\.)+localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\])(?::(\d{1,5}))?([/?#]\S*)?$/i
const FILE = /^((?:file:\/\/|~\/|\/|\.{1,2}\/)?[^\n:*?"<>|#]*[^\s/:*?"<>|#]\.x?html?)((?:\?[^\s#]*)?(?:#\S*)?)$/i
/** What in a text without marks is one, besides whole links. */
const WITHIN =
  /(?:http:\/\/)?(?:localhost|127\.0\.0\.1|0\.0\.0\.0):\d{2,5}(?:[/?#][\w\-.~%/?#[\]@!$&*+,;=:]*[\w\-~%/=&])?|(?<![\w:/.-])(?:~\/|\/|\.{1,2}\/)?(?:[\w.@+-]+\/)*[\w.@+-]+\.html?(?!\w|\/|\.\w)/gi

/** The page that `text` stands for, if it is nothing else. */
export function pageIn(text: string): PageLink | undefined {
  // As tools name a line: `page.html:12`.
  const said = text.trim().replace(/(\.x?html?)(?::\d+)+$/i, '$1')
  const here = HERE.exec(said)
  if (here) {
    const port = Number(here[2] ?? 80)
    const after = here[3] ?? '/'
    const name = here[1]!.toLowerCase()
    // The phone only has a port at 127.0.0.1.
    const host = /^(?:0\.0\.0\.0|\[)/.test(name) ? 'localhost' : name
    return port > 0 && port < 65536 ? { port, host, path: after.startsWith('/') ? after : `/${after}` } : undefined
  }
  const [, file, after = ''] = FILE.exec(said) ?? []
  // With spaces it may as well be a command, such as `open page.html`.
  if (!file || (/\s/.test(file) && !/^(?:file:\/\/|~?\/|\.{1,2}\/)/i.test(file))) {
    return undefined
  }
  return { file, after }
}

/** The same for a link of Markdown, which has its letters encoded. */
export function pageOfLink(url: string): PageLink | undefined {
  if (/^(?:file|https?):/i.test(url)) {
    return pageIn(url)
  }
  try {
    return pageIn(decodeURIComponent(url))
  } catch {
    return undefined
  }
}

/** What was typed: also just a port. */
export const pageTyped = (text: string): PageLink | undefined =>
  pageIn(/^\s*:?\d{2,5}(?:\/\S*)?\s*$/.test(text) ? `localhost:${text.trim().replace(/^:/, '')}` : text)

/** Text cut where pages are named in it: every second part is one. */
export function cutPages(text: string): string[] {
  const parts: string[] = []
  let from = 0
  // Most texts have none.
  if (/html?\b|localhost:|\d\.\d\.\d\.\d:/i.test(text)) {
    for (const found of text.matchAll(WITHIN)) {
      parts.push(text.slice(from, found.index), found[0])
      from = found.index + found[0].length
    }
  }
  return [...parts, text.slice(from)]
}

/** Such as `localhost:5173/about` or `docs/page.html`. */
export function nameOfPage(page: PageLink): string {
  if ('file' in page) {
    return page.file.replace(/^file:\/\//i, '') + page.after
  }
  return `${page.host}${page.port === 80 ? '' : `:${page.port}`}${page.path === '/' ? '' : page.path}`
}
