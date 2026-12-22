import { z } from 'zod'
import { lazyZodSchema } from '../../../../shared/schema/lazy-zod-schema'
import type { PluginHostCallOutcome } from '../../../../shared/plugins/frames/plugin-protocol'
import type { PendingCall } from './plugin-worker-requests'

const emission = lazyZodSchema(() =>
  z.strictObject({
    subscription: z.number().int().nonnegative(),
    event: z.unknown(),
    cursor: z.string().max(8192).optional()
  })
)

// Request IDs are local to a single worker process. Only live push requests own an emitter.
export async function emitWorkerTrigger(
  pending: ReadonlyMap<number, PendingCall>,
  params: unknown
): Promise<PluginHostCallOutcome> {
  const parsed = emission.safeParse(params)
  if (!parsed.success) {
    return { ok: false, code: 'invalid_params', error: 'Invalid trigger emission' }
  }
  const { subscription, event, cursor } = parsed.data
  const emit = pending.get(subscription)?.emit
  if (!emit) {
    return { ok: false, code: 'not_permitted', error: 'No active trigger subscription' }
  }
  try {
    await emit(event, cursor)
    return { ok: true, value: null }
  } catch {
    return { ok: false, code: 'action_failed', error: 'Trigger event refused' }
  }
}
