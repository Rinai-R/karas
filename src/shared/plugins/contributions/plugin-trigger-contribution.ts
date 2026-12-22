import { z } from 'zod'
import { lazyZodSchema } from '../../schema/lazy-zod-schema'
import { triggerConfigFieldsSchema } from './trigger-config-fields'
export type { TriggerConfigField } from './trigger-config-fields'

export const PLUGIN_TRIGGER_LIMIT = 32

export const pluginTriggerContributionSchema = lazyZodSchema(() => {
  const name = z.string().trim().min(1).max(128)
  const interval = z.number().int().min(1000).max(2_147_483_647)
  const common = {
    id: z.string().trim().min(1).max(512),
    source: z.string().trim().min(1).max(512),
    description: z.string().trim().min(1).max(512),
    title: name.optional(),
    configFields: triggerConfigFieldsSchema.optional(),
    eventTypes: z.array(name).min(1).max(64),
    defaultTrusted: z.boolean().optional(),
    debounceMs: z.number().int().min(0).max(60000).optional(),
    maxWaitMs: z.number().int().positive().max(300000).optional()
  }
  return z
    .discriminatedUnion('mode', [
      z.strictObject({
        ...common,
        mode: z.literal('stream').optional(),
        transport: z.enum(['push', 'pull']).optional(),
        intervalMs: interval.optional()
      }),
      z.strictObject({
        ...common,
        mode: z.literal('schedule'),
        cron: name.optional(),
        intervalMs: interval.optional(),
        timezone: name.optional(),
        graceMs: z.number().int().nonnegative().optional()
      }),
      z.strictObject({
        ...common,
        mode: z.literal('loop'),
        intervalMs: interval,
        maxRounds: z.number().int().positive().max(10000),
        budgetMs: interval,
        backoff: z.number().min(1).max(16).optional()
      })
    ])
    .refine(
      (value) => value.mode !== 'schedule' || Boolean(value.cron) !== Boolean(value.intervalMs),
      'Specify either cron or intervalMs'
    )
})

export type PluginTriggerContribution = z.infer<typeof pluginTriggerContributionSchema>

export const pluginTriggerEventSchema = lazyZodSchema(() =>
  z
    .object({
      source: z.string().trim().min(1),
      eventType: z.string().trim().min(1),
      dedupeKey: z.string().trim().min(1),
      convKey: z.string().trim().min(1),
      trusted: z.boolean(),
      payload: z.record(z.string(), z.unknown()),
      receivedAt: z.number().int().nonnegative().optional()
    })
    .strict()
)

export type PluginTriggerEvent = z.infer<typeof pluginTriggerEventSchema>

export type PluginGuardDecision = { allow: true } | { allow: false; reason: string; code?: string }
