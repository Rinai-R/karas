import {
  knowledgeName,
  knowledgeRequest,
  type KnowledgeRequest
} from '../../../shared/bots/bot-knowledge'
import { domainKey, passages, readmeIndex } from './markdown'
import { digest, page, queryPage, readPage, type KnowledgeDocument } from './page'
import { proposals, propose } from './proposal'
import { redactKnowledge } from './redact'
import { readScopedFile } from './scoped-file'

export type KnowledgeGrant = { source: string; root: string; domains: string[] }

const maxIndexBytes = 64 * 1024
const maxFileBytes = 256 * 1024
const maxTotalBytes = 2 * 1024 * 1024

async function documentsFor(grants: readonly KnowledgeGrant[], request: KnowledgeRequest) {
  const filter = request.action === 'propose' ? request.proposal.domain : request.domain
  const documents: KnowledgeDocument[] = []
  const sources = new Map<string, KnowledgeGrant | null>()
  for (const grant of grants) {
    const key = domainKey(grant.source)
    sources.set(key, sources.has(key) ? null : grant)
  }
  let remaining = maxTotalBytes
  let reads = 0
  async function load(root: string, path: string, limit: number) {
    if (remaining <= 0 || ++reads > 64) {
      throw new Error('Narrow the knowledge request to one source or domain.')
    }
    const text = await readScopedFile(root, path, Math.min(limit, remaining)).catch(() => null)
    if (text !== null) {
      remaining -= Buffer.byteLength(text)
    }
    return text
  }

  for (const grant of sources.values()) {
    if (!grant || (request.source && grant.source !== request.source)) {
      continue
    }
    const { root, source, domains } = grant
    if (!knowledgeName.safeParse(source).success || redactKnowledge(source) !== source) {
      continue
    }
    const selected = new Map<string, string>()
    for (const domain of domains) {
      if (filter && filter !== domain) {
        continue
      }
      if (!knowledgeName.safeParse(domain).success || redactKnowledge(domain) !== domain) {
        continue
      }
      selected.set(domainKey(domain), domain)
    }
    if (!selected.size) {
      continue
    }
    const readme = await load(root, 'README.md', maxIndexBytes)
    if (!readme) {
      continue
    }
    const index = readmeIndex(readme)
    for (const [key, domain] of selected) {
      const link = index.get(key)
      if (!link) {
        continue
      }
      const body = await load(root, link.relative, maxFileBytes)
      if (!body) {
        continue
      }
      const content = passages(body, link.title)
      if (!content.length) {
        continue
      }
      const scope = digest([source, root, domain, link.relative])
      documents.push({
        source,
        domain,
        title: link.title,
        keywords: link.keywords,
        scope,
        revision: digest([scope, link.title, link.keywords, content]),
        passages: content
      })
    }
  }
  return documents
}

export async function runKnowledge(
  grants: readonly KnowledgeGrant[],
  request: KnowledgeRequest,
  proposalDir: string
) {
  const parsed = knowledgeRequest.safeParse(request)
  if (!parsed.success) {
    throw new Error('Invalid knowledge request.')
  }
  const input = parsed.data
  const documents = await documentsFor(grants, input)
  switch (input.action) {
    case 'list': {
      const entries = documents.map(({ source, domain, title }) => ({ source, domain, title }))
      return page(entries, digest(['list', entries]), input.cursor)
    }
    case 'query':
      return queryPage(documents, input.query, input.cursor)
    case 'proposals':
      return proposals(proposalDir, documents, input.cursor)
    case 'read':
    case 'propose': {
      const [document] = documents
      if (!document) {
        throw new Error('Knowledge source or domain is unavailable.')
      }
      if (input.action === 'read') {
        return readPage(document, input.query, input.cursor)
      }
      return propose(
        proposalDir,
        grants.map((grant) => grant.root),
        document,
        input.proposal
      )
    }
  }
}
