import { z } from 'zod'
import { lazyZodSchema } from '../../../shared/schema/lazy-zod-schema'
import { pluginExecutionProfile } from '../../../shared/plugins/contributions/plugin-execution-profile'
import type { PluginTriggerEvent } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import {
  createPanelMessageBudget,
  structuredCloneMessageBytes
} from '../../../shared/plugins/frames/plugin-panel-message-budget'
import type { PluginService } from '../plugin-service'
import type { ValidDiscoveredPlugin } from '../discovery/plugin-discovery'
import type { PluginTriggerDriver, TriggerEngine } from '../triggers/trigger-engine'
import { pluginApprovedRevision } from '../workers/worker-admission/plugin-resident-worker'

const MAX_BATCH_BYTES = 1024 * 1024
const MAX_EVENT_BYTES = 256 * 1024
const workerEvent = lazyZodSchema(() =>
  z.strictObject({
    eventType: z.string().trim().min(1).max(128),
    dedupeKey: z.string().trim().min(1).max(1024),
    convKey: z.string().trim().min(1).max(1024),
    payload: z.record(z.string(), z.json())
  })
)
const workerBatch = lazyZodSchema(() =>
  z.strictObject({
    cursor: z.string().max(8192),
    events: z.array(workerEvent).max(256)
  })
)

type TriggerPlugins = Pick<
  PluginService,
  'getDiscovered' | 'findApprovedPlugin' | 'onChanged' | 'eventDelivery' | 'whenReady'
>

function workerDriver(
  service: TriggerPlugins,
  engine: TriggerEngine,
  plugin: ValidDiscoveredPlugin,
  revision: string
): PluginTriggerDriver {
  const { pluginKey } = plugin
  const budget = createPanelMessageBudget({
    maxBytes: MAX_EVENT_BYTES,
    maxMessages: 200,
    perMs: 10000
  })
  function approved(signal: AbortSignal) {
    signal.throwIfAborted()
    const current = service.findApprovedPlugin(pluginKey)
    if (!current || (current !== plugin && pluginApprovedRevision(current) !== revision)) {
      throw new Error('Trigger plugin changed or is no longer approved')
    }
    return current
  }
  function eventOf(source: string, event: z.infer<typeof workerEvent>): PluginTriggerEvent {
    return { ...event, source, trusted: false }
  }
  return {
    async pull(contributionId, instanceId, config, cursor, signal) {
      const worker = await service.eventDelivery.ensureWorker(approved(signal))
      approved(signal)
      const result = await worker.runTrigger(
        { transport: 'pull', contributionId, instanceId, config, cursor },
        signal
      )
      approved(signal)
      if (structuredCloneMessageBytes(result, MAX_BATCH_BYTES) > MAX_BATCH_BYTES) {
        throw new Error('Trigger batch exceeds 1 MiB')
      }
      const batch = workerBatch.parse(result)
      return {
        cursor: batch.cursor,
        events: batch.events.map((event) => eventOf(instanceId, event))
      }
    },
    async startPush(contributionId, instanceId, config, cursor, signal) {
      try {
        const worker = await service.eventDelivery.ensureWorker(approved(signal))
        approved(signal)
        await worker.runTrigger(
          { transport: 'push', contributionId, instanceId, config, cursor },
          signal,
          async (raw, next) => {
            approved(signal)
            const refused = budget.admit(
              Date.now(),
              structuredCloneMessageBytes(raw, MAX_EVENT_BYTES)
            )
            if (refused) {
              throw new Error(refused)
            }
            const event = eventOf(instanceId, workerEvent.parse(raw))
            const results = await engine.pushPlugin(
              pluginKey,
              contributionId,
              event,
              next,
              instanceId
            )
            if (
              results.length !== 1 ||
              results.some((result) => !result.accepted && !result.duplicate)
            ) {
              throw new Error('Trigger event refused')
            }
          }
        )
        throw new Error('Trigger subscription ended')
      } catch (error) {
        if (!signal.aborted) {
          throw error
        }
      }
    }
  }
}

export function observePluginTriggers(service: TriggerPlugins, engine: TriggerEngine): () => void {
  const installed = new Map<string, { revision: string; remove: () => void }>()
  const refresh = (): void => {
    const keep = new Set<string>()
    for (const plugin of service.getDiscovered()) {
      if ('error' in plugin) {
        continue
      }
      const { pluginKey, manifest } = plugin
      const declarations = manifest.contributes.triggers
      if (
        !declarations?.length ||
        declarations.some((entry) => entry.defaultTrusted) ||
        !service.eventDelivery.isRuntimeApproved(plugin)
      ) {
        continue
      }
      keep.add(pluginKey)
      const previous = installed.get(pluginKey)
      const revision = pluginApprovedRevision(plugin)
      if (previous?.revision === revision) {
        continue
      }
      previous?.remove()
      installed.delete(pluginKey)
      try {
        const driver =
          manifest.main && pluginExecutionProfile(manifest) === 'trusted-worker'
            ? workerDriver(service, engine, plugin, revision)
            : undefined
        const remove = engine.registerPlugin(pluginKey, manifest.version, declarations, driver)
        installed.set(pluginKey, { revision, remove })
      } catch (error) {
        console.warn('[triggers] refused plugin source', pluginKey, error)
      }
    }
    for (const [key, entry] of installed) {
      if (!keep.has(key)) {
        entry.remove()
        installed.delete(key)
      }
    }
  }
  const unsubscribe = service.onChanged(refresh)
  refresh()
  engine.setPluginDiscovery(service.whenReady())
  return unsubscribe
}
