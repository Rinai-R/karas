import { randomUUID } from 'node:crypto'
import { lstat, mkdir, opendir, realpath, rename, rm, writeFile } from 'node:fs/promises'
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from 'node:path'
import * as z from 'zod'
import {
  knowledgeName,
  knowledgeProposal,
  type KnowledgeProposal
} from '../../../shared/bots/bot-knowledge'
import { lazyZodSchema } from '../../../shared/schema/lazy-zod-schema'
import { digest, page, type KnowledgeDocument } from './page'
import { redactKnowledge } from './redact'
import { readScopedFile } from './scoped-file'

const pending = lazyZodSchema(() =>
  knowledgeProposal.extend({
    id: z.uuid(),
    source: knowledgeName,
    status: z.literal('pending'),
    createdAt: z.iso.datetime()
  })
)

type Pending = z.infer<typeof pending>

function scrub(proposal: Pending): Pending {
  return {
    ...proposal,
    section: redactKnowledge(proposal.section),
    oldVersion: redactKnowledge(proposal.oldVersion),
    oldFact: redactKnowledge(proposal.oldFact),
    newConclusion: redactKnowledge(proposal.newConclusion),
    evidence: redactKnowledge(proposal.evidence),
    applicableVersion: redactKnowledge(proposal.applicableVersion)
  }
}

function missing(error: unknown): error is Error & { code: 'ENOENT' } {
  return error instanceof Error && 'code' in error && error.code === 'ENOENT'
}

// Resolve existing parents before creating any folders, including when a parent is an alias.
async function destination(dir: string): Promise<string> {
  try {
    const info = await lstat(dir)
    if (!info.isDirectory()) {
      throw new Error('Invalid proposal directory.')
    }
    return await realpath(dir)
  } catch (error) {
    if (!missing(error) || dirname(dir) === dir) {
      throw error
    }
    return join(await destination(dirname(dir)), basename(dir))
  }
}

async function store(dir: string, roots: string[], scope: string, proposal: Pending) {
  const folder = await destination(resolve(dir))
  for (const root of roots) {
    const path = relative(await realpath(root), folder)
    if (!isAbsolute(path) && path !== '..' && !path.startsWith(`..${sep}`)) {
      throw new Error('Proposal directory overlaps a source.')
    }
  }
  await mkdir(folder, { recursive: true, mode: 0o700 })
  const name = `${Date.parse(proposal.createdAt)}.${scope}.${proposal.id}`
  const temp = join(folder, `${name}.tmp`)
  try {
    await writeFile(temp, JSON.stringify(proposal), { flag: 'wx', mode: 0o600 })
    await rename(temp, join(folder, `${name}.json`))
  } catch (error) {
    await rm(temp, { force: true }).catch(() => {})
    throw error
  }
}

export async function propose(
  dir: string,
  roots: string[],
  document: KnowledgeDocument,
  draft: KnowledgeProposal
) {
  const proposal = scrub({
    ...draft,
    source: document.source,
    domain: document.domain,
    status: 'pending',
    id: randomUUID(),
    createdAt: new Date().toISOString()
  })
  try {
    await store(dir, roots, document.scope, proposal)
  } catch {
    throw new Error('Could not store the pending knowledge proposal.')
  }
  return { proposal }
}

async function proposalNames(dir: string, scopes: Map<string, KnowledgeDocument>) {
  const names: string[] = []
  if (!scopes.size) {
    return names
  }
  try {
    for await (const entry of await opendir(dir)) {
      if (!entry.isFile()) {
        continue
      }
      const scope = /^\d{13}\.([\w-]{43})\.[a-f0-9-]{36}\.json$/.exec(entry.name)?.[1]
      if (scope && scopes.has(scope)) {
        names.push(entry.name)
      }
    }
  } catch (error) {
    if (!missing(error)) {
      throw new Error('Knowledge proposals are unavailable.')
    }
  }
  return names.sort((a, b) => b.localeCompare(a))
}

export async function proposals(dir: string, documents: KnowledgeDocument[], cursor?: string) {
  const scopes = new Map(documents.map((document) => [document.scope, document]))
  const names = await proposalNames(dir, scopes)
  const { results, ...pagination } = page(names, digest(names), cursor)
  const proposals: Pending[] = []
  for (const name of results) {
    const [time, scope, id] = name.split('.')
    const document = scopes.get(scope)
    if (!document) {
      continue
    }
    try {
      const raw = await readScopedFile(dir, name, 24 * 1024)
      const proposal = pending.parse(JSON.parse(raw))
      if (
        proposal.source === document.source &&
        proposal.domain === document.domain &&
        proposal.id === id &&
        Date.parse(proposal.createdAt) === Number(time)
      ) {
        proposals.push(scrub(proposal))
      }
    } catch {
      // An invalid or replaced record never grants access to an unverified payload.
      continue
    }
  }
  return { proposals, ...pagination }
}
