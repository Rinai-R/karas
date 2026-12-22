import { z } from 'zod'
import { lazyZodSchema } from '../../schema/lazy-zod-schema'
import { pluginConfigSchema } from '../contributions/trigger-config-fields'
import type { PluginJsonValue } from './plugin-host-api-storage-schemas'

export const WORKER_TRIGGER_RUN = 'trigger.run'
export const WORKER_TRIGGER_EMIT = 'trigger.emit'

export const workerTriggerRequestSchema = lazyZodSchema(() =>
  z.strictObject({
    transport: z.enum(['pull', 'push']),
    contributionId: z.string().min(1),
    instanceId: z.string().min(1),
    config: pluginConfigSchema,
    cursor: z.string().nullable()
  })
)

export type WorkerTriggerRequest = z.infer<typeof workerTriggerRequestSchema>
type TriggerContext = Omit<WorkerTriggerRequest, 'contributionId' | 'transport'> & {
  signal: AbortSignal
}
type TriggerEvent = {
  eventType: string
  dedupeKey: string
  convKey: string
  payload: Record<string, PluginJsonValue>
}
type TriggerBatch = { cursor: string; events: TriggerEvent[] }
type Emit = (event: TriggerEvent, cursor?: string) => Promise<void>
type Pull = (context: TriggerContext) => TriggerBatch | Promise<TriggerBatch>
type Push = (context: TriggerContext & { emit: Emit }) => void | Promise<void>
type Registration = { transport: 'pull'; handler: Pull } | { transport: 'push'; handler: Push }

export type WorkerTriggers = {
  api: {
    pull(id: string, handler: Pull): { dispose(): void }
    push(id: string, handler: Push): { dispose(): void }
  }
  run(request: WorkerTriggerRequest, signal: AbortSignal, emit: Emit): Promise<TriggerBatch | void>
}

export function createWorkerTriggers(): WorkerTriggers {
  const handlers = new Map<string, { registration: Registration; controller: AbortController }>()
  function register(id: string, registration: Registration) {
    if (!id || typeof registration.handler !== 'function' || handlers.has(id)) {
      throw new TypeError(`Invalid or duplicate trigger handler for ${id}`)
    }
    const controller = new AbortController()
    handlers.set(id, { registration, controller })
    return {
      dispose() {
        if (handlers.get(id)?.registration === registration) {
          handlers.delete(id)
          controller.abort()
        }
      }
    }
  }
  return {
    api: Object.freeze({
      pull: (id: string, handler: Pull) => register(id, { transport: 'pull', handler }),
      push: (id: string, handler: Push) => register(id, { transport: 'push', handler })
    }),
    async run({ contributionId, transport, ...context }, requestSignal, emit) {
      const entry = handlers.get(contributionId)
      if (entry?.registration.transport !== transport) {
        throw new Error(`No ${transport} handler for trigger ${contributionId}`)
      }
      const { registration, controller } = entry
      const signal = AbortSignal.any([requestSignal, controller.signal])
      if (registration.transport === 'pull') {
        return registration.handler({ ...context, signal })
      }
      await registration.handler({ ...context, signal, emit })
      // The request owns the subscription until the host cancels it.
      if (!signal.aborted) {
        const stopped = Promise.withResolvers<void>()
        signal.addEventListener('abort', () => stopped.resolve(), { once: true })
        await stopped.promise
      }
      return undefined
    }
  }
}
