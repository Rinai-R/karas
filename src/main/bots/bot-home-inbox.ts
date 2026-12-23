import { setTimeout as delay } from 'node:timers/promises'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type {
  BotHomeEvent,
  BotHomeEventInput
} from '../runtime/orchestration/db/bot-home/event-types'
import { isBotHomeSwitching } from './bot-home-guard'
import { inboxStore } from './bot-home-inbox-store'
import { isBotHomeAutomationActive } from './bot-home-automation'
import { isBotHomeMailCurrent, settleBotHomeTopic } from './bot-home-mail'
import { deliverBotHomeEvent } from './bot-tui-delivery'

export type {
  BotHomeEvent,
  AcceptedBotHomeEvent
} from '../runtime/orchestration/db/bot-home/event-types'

type Flight = { id?: string; signal: AbortController; again: boolean }
type Scheduler = {
  active: Map<string, Flight>
  attention: Set<string>
  gates: Map<string, { botId: string; wanted: () => boolean }>
  interval?: NodeJS.Timeout
  stopped: boolean
}
const schedulers = new WeakMap<OrcaRuntimeService, Scheduler>()

function scheduler(runtime: OrcaRuntimeService): Scheduler {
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

export function botHomePendingCount(runtime: OrcaRuntimeService, botId: string) {
  return inboxStore(runtime, { kind: 'count', botId })
}

export async function enqueueBotHomeEvent(
  runtime: OrcaRuntimeService,
  { beforeDelivery, ...input }: BotHomeEventInput & { beforeDelivery?: () => boolean }
) {
  const result = await inboxStore(runtime, { kind: 'insert', input })
  if (result.acceptedAt === null && beforeDelivery) {
    scheduler(runtime).gates.set(result.id, { botId: input.botId, wanted: beforeDelivery })
  }
  scheduleBotHomeInbox(runtime, input.botId)
  return result
}

export function getBotHomeAcceptance(
  runtime: OrcaRuntimeService,
  botId: string,
  operationId: string
) {
  return inboxStore(runtime, { kind: 'acceptance', botId, operationId })
}

export async function waitForBotHomeAcceptance(
  runtime: OrcaRuntimeService,
  id: string,
  signal?: AbortSignal
) {
  for (;;) {
    signal?.throwIfAborted()
    const status = await inboxStore(runtime, { kind: 'status', id })
    if (!status || status.state === 'cancelled') {
      throw new Error('bot_home_event_cancelled')
    }
    if (status.acceptedAt !== null) {
      return status.acceptedAt
    }
    await delay(1000, undefined, { signal, ref: false })
  }
}

export async function cancelBotHomeEvent(runtime: OrcaRuntimeService, id: string) {
  const state = scheduler(runtime)
  state.gates.delete(id)
  for (const flight of state.active.values()) {
    if (flight.id === id) {
      flight.signal.abort()
    }
  }
  await inboxStore(runtime, { kind: 'cancel', id })
}

export function pauseBotHomeInbox(runtime: OrcaRuntimeService, botId: string) {
  scheduler(runtime).active.get(botId)?.signal.abort()
  return inboxStore(runtime, { kind: 'pause', botId })
}

export function deleteBotHomeInbox(runtime: OrcaRuntimeService, botId: string) {
  const state = scheduler(runtime)
  state.active.get(botId)?.signal.abort()
  state.attention.delete(botId)
  for (const [id, gate] of state.gates) {
    if (gate.botId === botId) {
      state.gates.delete(id)
    }
  }
  return inboxStore(runtime, { kind: 'delete', botId })
}

/** An explicit open releases a deliberate close and allows another attempt after repeated failures. */
export function wakeBotHomeInbox(runtime: OrcaRuntimeService, botId: string) {
  scheduler(runtime).attention.delete(botId)
  void inboxStore(runtime, { kind: 'wake', botId }).then(
    () => scheduleBotHomeInbox(runtime, botId),
    deferred
  )
}

function deferred() {
  // Source text, tool credentials and receipts must never enter logs, including through errors.
  console.warn('[bots] Inbox reconciliation deferred until the next scan.')
}

export async function botHomeEventWanted(runtime: OrcaRuntimeService, event: BotHomeEvent) {
  if (event.acceptedAt !== null) {
    return true
  }
  if (event.source === 'automation') {
    return (
      scheduler(runtime).gates.get(event.id)?.wanted() ?? isBotHomeAutomationActive(runtime, event)
    )
  }
  return (
    (event.source !== 'topic' && event.source !== 'mail') || isBotHomeMailCurrent(runtime, event)
  )
}

async function processHead(runtime: OrcaRuntimeService, botId: string, flight: Flight) {
  const event = await inboxStore(runtime, { kind: 'head', botId })
  if (!event || flight.signal.signal.aborted || isBotHomeSwitching(botId)) {
    return
  }
  flight.id = event.id
  const state = scheduler(runtime)
  if (event.failures >= 6 && !state.attention.has(botId)) {
    state.attention.add(botId)
    runtime.notifyBotsChanged({ kinds: ['bot'] })
  }
  try {
    if (event.acceptedAt !== null) {
      if (event.source === 'mail' || event.source === 'topic') {
        await settleBotHomeTopic(runtime, { ...event, acceptedAt: event.acceptedAt })
      }
      await inboxStore(runtime, { kind: 'settle', id: event.id })
      if (state.attention.delete(botId)) {
        runtime.notifyBotsChanged({ kinds: ['bot'] })
      }
      flight.again = true
      return
    }
    if (event.failures >= 6 || !runtime.bots.enabled()) {
      return
    }
    if (!(await botHomeEventWanted(runtime, event))) {
      await cancelBotHomeEvent(runtime, event.id)
      flight.again = true
      return
    }
    const beforeDelivery = () => {
      const wanted =
        state.gates.get(event.id)?.wanted() ??
        (event.source !== 'automation' || isBotHomeAutomationActive(runtime, event))
      if (!wanted) {
        void cancelBotHomeEvent(runtime, event.id).catch(deferred)
      }
      return (
        wanted &&
        ((event.source !== 'topic' && event.source !== 'mail') ||
          isBotHomeMailCurrent(runtime, event))
      )
    }
    await deliverBotHomeEvent({ runtime, event, signal: flight.signal.signal, beforeDelivery })
    if (event.source === 'automation' && state.gates.has(event.id)) {
      const status = await inboxStore(runtime, { kind: 'status', id: event.id })
      if (status?.acceptedAt !== null) {
        state.gates.delete(event.id)
      }
    }
  } catch {
    if (!flight.signal.signal.aborted) {
      // A delivery that already claimed the event records its own backoff with the newer attempt.
      await inboxStore(runtime, {
        kind: 'retry',
        id: event.id,
        attempt: event.attempt,
        settling: event.acceptedAt !== null,
        delayMs: Math.min(300_000, 5000 * 2 ** event.failures)
      })
    }
  }
}

/** Every path, including an early ack and a periodic retry, shares this per-Bot writer. */
export function scheduleBotHomeInbox(runtime: OrcaRuntimeService, botId: string) {
  const state = scheduler(runtime)
  if (state.stopped) {
    return
  }
  const running = state.active.get(botId)
  if (running) {
    running.again = true
    return
  }
  const flight: Flight = { signal: new AbortController(), again: false }
  state.active.set(botId, flight)
  void processHead(runtime, botId, flight)
    .catch(deferred)
    .finally(() => {
      state.active.delete(botId)
      if (flight.again) {
        scheduleBotHomeInbox(runtime, botId)
      }
    })
}

export function botHomeEventAccepted(runtime: OrcaRuntimeService, botId: string, id: string) {
  const state = scheduler(runtime)
  state.gates.delete(id)
  if (state.attention.delete(botId)) {
    runtime.notifyBotsChanged({ kinds: ['bot'] })
  }
  scheduleBotHomeInbox(runtime, botId)
}

export function startBotHomeInbox(runtime: OrcaRuntimeService) {
  const state = scheduler(runtime)
  state.stopped = false
  let scanning = false
  const scan = async () => {
    if (scanning || state.stopped || !runtime.bots.enabled() || !runtime.bots.list().length) {
      return
    }
    scanning = true
    try {
      for (const botId of await inboxStore(runtime, { kind: 'due' })) {
        if (!state.active.has(botId) && !state.stopped) {
          scheduleBotHomeInbox(runtime, botId)
        }
      }
    } finally {
      scanning = false
    }
  }
  const check = () => void scan().catch(deferred)
  clearInterval(state.interval)
  state.interval = setInterval(check, 5000)
  state.interval.unref()
  check()
  return () => {
    clearInterval(state.interval)
    state.stopped = true
    for (const flight of state.active.values()) {
      flight.signal.abort()
    }
    state.gates.clear()
  }
}
