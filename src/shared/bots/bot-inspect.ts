import { z } from 'zod'
import { lazyZodSchema } from '../schema/lazy-zod-schema'

export const inspectActions = ['list', 'read', 'search', 'status', 'diff', 'log'] as const
export const inspectRequest = lazyZodSchema(() =>
  z.strictObject({
    action: z.enum(inspectActions),
    member: z.string().min(1).max(256).optional(),
    path: z.string().min(1).max(1024).optional(),
    query: z.string().min(1).max(256).optional()
  })
)
export type InspectRequest = z.infer<typeof inspectRequest>
