import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { inboxStore } from './bot-home-inbox-store'
export type Flight = { id?: string; signal: AbortController; again: boolean }
type Scheduler = {
  active: Map<string, Flight>
  attention: Set<string>
  gates: Map<string, { botId: string; wanted: () => boolean }>
  interval?: NodeJS.Timeout
  stopped: boolean
}
const schedulers = new WeakMap<OrcaRuntimeService, Scheduler>()

export function scheduler(runtime: OrcaRuntimeService): Scheduler {
  let state = schedulers.get(runtime)
  if (!state) {
    state = { active: new Map(), attention: new Set(), gates: new Map(), stopped: false }
    schedulers.set(runtime, state)
  }
  return state
}

export function botHomeInboxNeedsAttention(runtime: OrcaRuntimeService, botId: string) {
  return scheduler(runtime).attention.has(botId)
}

export function pauseBotHomeInbox(runtime: OrcaRuntimeService, botId: string) {
  scheduler(runtime).active.get(botId)?.signal.abort()
  return inboxStore(runtime, { kind: 'pause', botId })
}
