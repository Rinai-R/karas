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

const addresses = new WeakMap<OrcaRuntimeService, Map<string, string>>()
/** A Run names its coordinator by pane or conversation. Knowing which are this Bot's lets its next
 *  process or surface take a Run back without losing the reports still owed to the Bot. */
export function noteBotHome(runtime: OrcaRuntimeService, botId: string, address: string) {
  const noted = addresses.get(runtime) ?? new Map<string, string>()
  addresses.set(runtime, noted)
  if (noted.get(botId) === address) {
    return
  }
  noted.set(botId, address)
  void inboxStore(runtime, { kind: 'home', botId, address }).catch(() => {
    noted.delete(botId)
    console.warn('[bots] Could not record a Bot Home. The next open retries.')
  })
}

export function isBotHomeMailComing(runtime: OrcaRuntimeService, botId: string) {
  return inboxStore(runtime, { kind: 'coming', botId })
}

export function pauseBotHomeInbox(runtime: OrcaRuntimeService, botId: string) {
  scheduler(runtime).active.get(botId)?.signal.abort()
  return inboxStore(runtime, { kind: 'pause', botId })
}
