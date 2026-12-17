import { z } from 'zod'
import { lazyZodSchema } from '../../schema/lazy-zod-schema'

export const PLUGIN_TRIGGER_LIMIT = 32

export const pluginTriggerContributionSchema = lazyZodSchema(() =>
  z
    .object({
      id: z.string().trim().min(1),
      source: z.string().trim().min(1),
      description: z.string().trim().min(1),
      eventTypes: z.array(z.string().trim().min(1)).min(1),
      defaultTrusted: z.boolean().optional()
    })
    .strict()
)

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
