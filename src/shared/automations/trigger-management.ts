import { z } from 'zod'
import { parseGitHubRepositorySlug } from '../github/repositories/repository-slug'
import { lazyZodSchema } from '../schema/lazy-zod-schema'
import type { PluginTriggerContribution } from '../plugins/contributions/plugin-trigger-contribution'
import { pluginConfigSchema } from '../plugins/contributions/trigger-config-fields'
export { validateTriggerConfig } from '../plugins/contributions/trigger-config-fields'

export const DEFAULT_TRIGGER_PULL_INTERVAL_MS = 60_000

// The polling query binds the PR number as a GraphQL Int.
export const triggerPrNumberSchema = lazyZodSchema(() => z.int32().positive())

export const triggerPatchSchema = lazyZodSchema(() => {
  const ms = z.number().int().min(0).max(2_147_483_647)
  return z.strictObject({
    enabled: z.boolean().optional(),
    name: z.string().trim().min(1).max(128).optional(),
    pluginConfig: pluginConfigSchema.optional(),
    botId: z.string().trim().min(1).max(256).nullable().optional(),
    repository: z
      .string()
      .trim()
      .max(256)
      .refine((slug) => parseGitHubRepositorySlug(slug) !== null, 'Expected a GitHub owner/repo')
      .nullable()
      .optional(),
    prompt: z.string().trim().min(1).max(4000).optional(),
    cron: z.string().trim().min(1).max(256).nullable().optional(),
    timezone: z.string().trim().min(1).max(128).optional(),
    intervalMs: ms.min(1000).optional(),
    graceMs: ms.optional(),
    maxRounds: z.number().int().min(1).max(10000).optional(),
    budgetMs: ms.min(1000).optional(),
    backoff: z.number().min(1).max(16).optional(),
    debounceMs: ms.max(60000).optional(),
    maxWaitMs: ms.min(1).max(300000).optional(),
    prNumber: triggerPrNumberSchema.nullable().optional()
  })
})
export type TriggerPatch = z.infer<typeof triggerPatchSchema>

export const triggerRequestSchema = lazyZodSchema(() => {
  const id = z.string().trim().min(1).max(512)
  return z.discriminatedUnion('op', [
    z.strictObject({ op: z.literal('list') }),
    z.strictObject({ op: z.literal('templates') }),
    z.strictObject({
      op: z.literal('create'),
      templateId: z.string().trim().min(1).max(1024),
      patch: triggerPatchSchema
    }),
    z.strictObject({ op: z.literal('delete'), id }),
    z.strictObject({ op: z.literal('configure'), id, patch: triggerPatchSchema }),
    z.strictObject({ op: z.literal('test'), id, key: id.optional(), dryRun: z.boolean() })
  ])
})
export type TriggerRequest = z.infer<typeof triggerRequestSchema>
export type TriggerTemplate = PluginTriggerContribution & {
  pluginId?: string
  pluginVersion?: string
  shadow?: boolean
}
export type TriggerSourceView = {
  templateId?: string
  name?: string
  pluginId?: string
  pluginVersion?: string
  removable?: boolean
  id: string
  mode: 'schedule' | 'loop' | 'stream'
  description: string
  enabled: boolean
  shadow: boolean
  health: string
  cursor: string | null
  lastAt: number | null
  config: TriggerPatch
}
export type TriggerHistory = {
  id: number
  source: string
  convKey: string
  count: number
  at: number
  status: string
  detail: string | null
}
export type TriggerSnapshot = {
  templates?: TriggerTemplate[]
  createdId?: string
  sources: TriggerSourceView[]
  history: TriggerHistory[]
  bots: { id: string; name: string }[]
  result?: string
}
