import { createHash } from 'node:crypto'
import { realpath } from 'node:fs/promises'
import { isAbsolute, join, relative, sep } from 'node:path'
import { z } from 'zod'
import type { Bot } from '../../../shared/bot-types'
import { knowledgeName } from '../../../shared/bots/bot-knowledge'
import { lazyZodSchema } from '../../../shared/schema/lazy-zod-schema'
import { profileStateRoot } from '../profile-state-root'
import { readScopedFile, scopedDirectory } from './scoped-file'
import type { KnowledgeGrant } from './index'

const config = lazyZodSchema(() => {
  const domains = z.array(knowledgeName).min(1).max(100)
  return z.strictObject({
    sources: z
      .array(
        z.strictObject({ source: knowledgeName, root: z.string().refine(isAbsolute), domains })
      )
      .max(32),
    bindings: z
      .array(
        z.strictObject({
          botId: z.string().min(1),
          projectId: z.string().min(1).optional(),
          source: knowledgeName,
          domains,
          debugKeyHash: z
            .string()
            .regex(/^[a-f0-9]{64}$/u)
            .optional()
        })
      )
      .max(256)
  })
})

type BoundBot = Pick<Bot, 'id' | 'projectId'>

function overlaps(a: string, b: string): boolean {
  const inside = (base: string, child: string) => {
    const path = relative(base, child)
    return path !== '..' && !path.startsWith(`..${sep}`) && !isAbsolute(path)
  }
  return inside(a, b) || inside(b, a)
}

export function proposalDirectory(bot: BoundBot, profile = profileStateRoot()): string {
  const scope = createHash('sha256')
    .update(JSON.stringify([bot.id, bot.projectId]))
    .digest('hex')
  return join(profile, 'bot-knowledge-proposals', scope)
}

async function configuration(profile: string) {
  try {
    const text = await readScopedFile(profile, 'bot-knowledge.json', 128 * 1024)
    return config.parse(JSON.parse(text))
  } catch (error) {
    if (error instanceof Error && 'code' in error && error.code === 'ENOENT') {
      return { sources: [], bindings: [] }
    }
    throw error
  }
}

/** A project can never be a route around another bot's domain allowlist. */
export async function assertProjectSeparate(
  root: string,
  profile = profileStateRoot()
): Promise<void> {
  if (overlaps(root, await realpath(profile).catch(() => profile))) {
    throw new Error('Project overlaps the Host profile.')
  }
  const { sources } = await configuration(profile)
  for (const source of sources) {
    if (overlaps(root, await scopedDirectory(source.root))) {
      throw new Error('Project overlaps a knowledge source.')
    }
  }
}

export async function knowledgeBindings(
  bot: BoundBot,
  debugKey?: string,
  profile = profileStateRoot()
): Promise<KnowledgeGrant[]> {
  const { sources, bindings } = await configuration(profile)
  const digest = debugKey && createHash('sha256').update(debugKey).digest('hex')
  const grants: KnowledgeGrant[] = []
  const seen = new Set<string>()
  for (const binding of bindings) {
    if (binding.botId !== bot.id || binding.projectId !== bot.projectId) {
      continue
    }
    if (debugKey !== undefined && (!digest || digest !== binding.debugKeyHash)) {
      continue
    }
    const roots = sources.filter((source) => source.source === binding.source)
    if (roots.length !== 1 || seen.has(binding.source)) {
      throw new Error('Ambiguous knowledge binding.')
    }
    seen.add(binding.source)
    const source = roots[0]!
    const domains = binding.domains.filter((domain) => source.domains.includes(domain))
    if (!domains.length) {
      continue
    }
    const root = await scopedDirectory(source.root)
    if (overlaps(root, await scopedDirectory(profile))) {
      throw new Error('Knowledge sources must be outside the profile.')
    }
    grants.push({ source: source.source, root, domains })
  }
  return grants
}
