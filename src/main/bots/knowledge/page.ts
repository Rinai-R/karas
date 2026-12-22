import { createHash } from 'node:crypto'
import type { Passage } from './markdown'

export type KnowledgeDocument = {
  source: string
  domain: string
  title: string
  keywords: string
  scope: string
  revision: string
  passages: Passage[]
}

export type KnowledgeExcerpt = Passage & {
  source: string
  domain: string
  endLine: number
  version: string
  more: boolean
  cursor?: string
}

export function digest(value: unknown): string {
  return createHash('sha256').update(JSON.stringify(value)).digest('base64url')
}

function position(cursor: string | undefined, revision: string, length: number) {
  if (!cursor) {
    return { index: 0, offset: 0 }
  }
  const parts = /^([\w-]+)\.(\d+)\.(\d+)$/.exec(cursor)
  if (!parts || parts[1] !== revision || Number(parts[2]) >= length) {
    throw new Error('Knowledge changed or cursor is invalid. Start again.')
  }
  return { index: Number(parts[2]), offset: Number(parts[3]) }
}

const pageSize = 3
const budget = 800 * 4

export function page<T>(items: T[], revision: string, cursor?: string) {
  const { index, offset } = position(cursor, revision, items.length)
  if (offset) {
    throw new Error('Invalid knowledge cursor.')
  }
  const end = index + pageSize
  const results = items.slice(index, end)
  return end < items.length
    ? { results, more: true, cursor: `${revision}.${end}.0` }
    : { results, more: false }
}

type Hit = { document: KnowledgeDocument; index: number; offset: number; score: number }

function ranked(documents: KnowledgeDocument[], query: string | undefined) {
  const words = [...new Set(query?.toLowerCase().match(/[\p{L}\p{N}_.-]+/gu))].slice(0, 16)
  const hits: Hit[] = []
  for (const document of documents) {
    const topic = `${document.domain} ${document.title} ${document.keywords}`.toLowerCase()
    for (const [index, passage] of document.passages.entries()) {
      const title = passage.title.toLowerCase()
      const content = passage.text.toLowerCase()
      let score = 0
      let first = content.length
      for (const word of words) {
        const match = content.indexOf(word)
        if (match !== -1) {
          score += 2
          first = Math.min(first, match)
        }
        if (title.includes(word)) {
          score += 4
        }
        if (topic.includes(word)) {
          score += 1
        }
      }
      if (score || !query) {
        const offset =
          first < content.length && passage.text.length > budget / 12
            ? Math.min(passage.text.length - 1, Math.max(first - 80, 0))
            : 0
        hits.push({ document, index, offset, score })
      }
    }
  }
  return hits.sort((a, b) => b.score - a.score)
}

function lineAt(passage: Passage, offset: number): number {
  let line = passage.startLine
  for (let i = 0; i < offset; i++) {
    if (passage.text[i] === '\n') {
      line++
    }
  }
  return line
}

function excerpt(document: KnowledgeDocument, index: number, offset: number, limit: number) {
  const { source, domain, revision, passages } = document
  const passage = passages[index]
  const body = passage.text
  if (offset >= body.length) {
    throw new Error('Invalid knowledge cursor.')
  }
  if (/^[\uDC00-\uDFFF]$/.test(body[offset])) {
    offset--
  }
  let end = offset
  let used = 0
  // Estimate four ASCII bytes or one non-ASCII character per token, keeping pairs intact.
  for (const char of body.slice(offset)) {
    const cost = char.charCodeAt(0) < 128 ? 1 : 4
    if (used + cost > limit) {
      break
    }
    used += cost
    end += char.length
  }
  const startLine = lineAt(passage, offset)
  const text = body.slice(offset, end)
  const nextIndex = end < body.length ? index : index + 1
  const nextOffset = end < body.length ? end : 0
  const more = nextIndex < passages.length
  const result: KnowledgeExcerpt = {
    source,
    domain,
    title: passage.title,
    startLine,
    endLine: startLine + text.split('\n').length - 1,
    verifiedAt: passage.verifiedAt,
    version: passage.version ?? revision,
    text,
    more,
    ...(more ? { cursor: `${revision}.${nextIndex}.${nextOffset}` } : {})
  }
  return { result, used, nextIndex, nextOffset }
}

export function readPage(document: KnowledgeDocument, query?: string, cursor?: string) {
  const { revision, passages } = document
  const start =
    query && !cursor ? ranked([document], query)[0] : position(cursor, revision, passages.length)
  if (!start) {
    return { results: [], more: false }
  }
  let { index, offset } = start
  let remaining = budget
  const results: KnowledgeExcerpt[] = []
  while (index < passages.length && remaining >= 4 && results.length < pageSize) {
    const chunk = excerpt(document, index, offset, remaining)
    results.push(chunk.result)
    remaining -= chunk.used
    index = chunk.nextIndex
    offset = chunk.nextOffset
  }
  const next = results.at(-1)?.cursor
  return next ? { results, more: true, cursor: next } : { results, more: false }
}

export function queryPage(documents: KnowledgeDocument[], query?: string, cursor?: string) {
  const revision = digest(['query', query, documents.map((doc) => doc.revision)])
  const matches = page(ranked(documents, query), revision, cursor)
  let remaining = budget
  const results = matches.results.map(({ document, index, offset }, i) => {
    const limit = Math.floor(remaining / (matches.results.length - i))
    const { result, used } = excerpt(document, index, offset, limit)
    remaining -= used
    return result
  })
  return { ...matches, results }
}
