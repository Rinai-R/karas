import * as z from 'zod'
import { lazyZodSchema } from '../schema/lazy-zod-schema'

const event = () => ({ id: z.string().uuid(), botToken: z.string().min(1) })

export const BotInboxRead = lazyZodSchema(() =>
  z.strictObject({ ...event(), cursor: z.string().max(96).optional() })
)
export const BotInboxAck = lazyZodSchema(() =>
  z.strictObject({ ...event(), receipt: z.string().regex(/^[a-f0-9]{64}$/) })
)
export const BotInboxReply = lazyZodSchema(() =>
  z.strictObject({ ...event(), reply: z.string().min(1) })
)
