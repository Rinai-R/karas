import { randomUUID } from 'node:crypto'
import type {
  PluginTriggerContribution,
  PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { PluginTriggerIngestResult } from './plugin-trigger-host'
import { feishuShadowEvent } from './trigger-streams'

export async function injectTestEvents(
  source: PluginTriggerContribution,
  submit: (event: PluginTriggerEvent) => Promise<PluginTriggerIngestResult>,
  dryRun: boolean,
  key: string = randomUUID(),
  instanceId = source.source
): Promise<string> {
  const convKey = `test/${dryRun ? 'preview' : 'live'}/${key}`
  let accepted = 0
  for (const index of [1, 1, 2]) {
    const dedupeKey = `${convKey}/${index}`
    const event =
      source.id === 'builtin:feishu-stream'
        ? feishuShadowEvent(dedupeKey, convKey, 'Test event', instanceId)
        : {
            source: instanceId,
            eventType: source.eventTypes[0]!,
            convKey,
            dedupeKey,
            trusted: source.defaultTrusted === true,
            payload: { test: index }
          }
    const result = await submit(event)
    if (result.accepted) {
      accepted++
    } else if (!result.duplicate) {
      throw new Error(result.reason)
    }
  }
  return `${accepted} accepted · ${3 - accepted} duplicate`
}
