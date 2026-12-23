import { z } from 'zod'
import { lazyZodSchema } from '../schema/lazy-zod-schema'
import { knowledgeRequest } from './bot-knowledge'
import { inspectRequest } from './bot-inspect'

const caller = () =>
  z.union([
    z.strictObject({ sessionId: z.string().min(1), proof: z.string().min(1).max(256) }),
    z.strictObject({ botId: z.string().min(1), debugKey: z.string().min(32).max(256) })
  ])
export const BotKnowledge = lazyZodSchema(() =>
  z.strictObject({ caller: caller(), request: knowledgeRequest })
)
export const BotInspect = lazyZodSchema(() =>
  z.strictObject({ caller: caller(), request: inspectRequest })
)
export const BotGuide = lazyZodSchema(() =>
  z.strictObject({
    topic: z.string().min(1).max(40),
    sessionId: z.string().optional(),
    botToken: z.string().min(1).optional()
  })
)
export type PrivateCaller = z.infer<typeof BotKnowledge>['caller']
