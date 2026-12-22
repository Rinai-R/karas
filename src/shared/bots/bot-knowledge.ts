import * as z from 'zod'
import { lazyZodSchema } from '../schema/lazy-zod-schema'

export const knowledgeName = lazyZodSchema(() =>
  z
    .string()
    .max(96)
    .regex(/^[\p{L}\p{N}][\p{L}\p{M}\p{N} _.-]*$/u)
)

export const knowledgeProposal = lazyZodSchema(() => {
  const fact = z.string().trim().min(1).max(768)
  const version = z.string().trim().min(1).max(96)
  return z.strictObject({
    domain: knowledgeName,
    section: z.string().trim().min(1).max(160),
    oldVersion: version,
    oldFact: fact,
    newConclusion: fact,
    evidence: fact,
    verifiedAt: z.iso.date(),
    applicableVersion: version
  })
})
export type KnowledgeProposal = z.infer<typeof knowledgeProposal>

export const knowledgeRequest = lazyZodSchema(() => {
  const cursor = z.string().min(1).max(128).optional()
  const filters = { source: knowledgeName.optional(), domain: knowledgeName.optional(), cursor }
  const query = z.string().trim().min(1).max(256).optional()
  return z.discriminatedUnion('action', [
    z.strictObject({ action: z.literal('list'), ...filters }),
    z.strictObject({ action: z.literal('query'), ...filters, query }),
    z.strictObject({
      action: z.literal('read'),
      source: knowledgeName,
      domain: knowledgeName,
      query,
      cursor
    }),
    z.strictObject({
      action: z.literal('propose'),
      source: knowledgeName,
      proposal: knowledgeProposal
    }),
    z.strictObject({ action: z.literal('proposals'), ...filters })
  ])
})
export type KnowledgeRequest = z.infer<typeof knowledgeRequest>
