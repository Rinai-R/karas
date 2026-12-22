import * as z from 'zod'
import { lazyZodSchema } from '../schema/lazy-zod-schema'

const reference = () => z.string().trim().min(1).max(4096)
const change = () => ({ eventId: reference(), version: z.number().int().nonnegative() })

export const WorkerReportsPending = lazyZodSchema(() =>
  z.strictObject({
    cursor: reference().optional(),
    limit: z.number().int().min(1).max(100).optional()
  })
)
export const WorkerReportsReceive = lazyZodSchema(() =>
  z.strictObject({
    ...change(),
    operationId: reference()
  })
)
export const WorkerReportsResolve = lazyZodSchema(() =>
  z.strictObject({
    ...change(),
    actionRef: reference()
  })
)
export const WorkerReportsEscalate = lazyZodSchema(() => z.strictObject(change()))
