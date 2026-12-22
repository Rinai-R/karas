import type { TriggerPatch } from '../../../shared/automations/trigger-management'
import {
  latestAutomationOccurrenceAtOrBefore,
  nextAutomationOccurrenceAfter
} from '../../../shared/automations/scheduling/automation-schedule-occurrences'
import type {
  PluginTriggerContribution,
  PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { TriggerCheckpoint } from './trigger-journal'
import { isPullRequestClosed, pollGithub } from './trigger-streams'

export const builtinTriggers: PluginTriggerContribution[] = [
  {
    id: 'builtin:schedule',
    source: 'builtin:schedule',
    mode: 'schedule',
    description: 'Daily review',
    cron: '0 9 * * *',
    graceMs: 3600000,
    eventTypes: ['scheduled'],
    defaultTrusted: true
  },
  {
    id: 'builtin:loop',
    source: 'builtin:loop',
    mode: 'loop',
    description: 'Status watch',
    intervalMs: 60000,
    budgetMs: 3600000,
    maxRounds: 12,
    backoff: 1.5,
    eventTypes: ['round'],
    defaultTrusted: true
  },
  {
    id: 'builtin:github-stream',
    source: 'builtin:github-stream',
    mode: 'stream',
    transport: 'pull',
    description: 'GitHub',
    intervalMs: 300000,
    eventTypes: ['issue', 'pull_request', 'check'],
    debounceMs: 1000,
    maxWaitMs: 5000,
    defaultTrusted: true
  },
  {
    id: 'builtin:feishu-stream',
    source: 'builtin:feishu-stream',
    mode: 'stream',
    transport: 'push',
    description: 'Feishu · Shadow',
    eventTypes: ['message'],
    debounceMs: 500,
    maxWaitMs: 3000,
    defaultTrusted: false
  }
]

export function triggerDefaults(source: PluginTriggerContribution): TriggerPatch {
  const common = {
    enabled: false,
    prompt: source.description,
    debounceMs: source.debounceMs ?? 250,
    maxWaitMs: source.maxWaitMs ?? 2000
  }
  switch (source.mode) {
    case 'schedule':
      return {
        ...common,
        cron: source.cron ?? null,
        timezone: source.timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone,
        intervalMs: source.intervalMs ?? 86400000,
        graceMs: source.graceMs ?? 3600000
      }
    case 'loop':
      return {
        ...common,
        intervalMs: source.intervalMs,
        budgetMs: source.budgetMs,
        maxRounds: source.maxRounds,
        backoff: source.backoff ?? 1
      }
    case 'stream':
    case undefined:
      return { ...common, intervalMs: source.intervalMs }
  }
}

export function initialCheckpoint(
  source: PluginTriggerContribution,
  config: TriggerPatch,
  now: number
): TriggerCheckpoint {
  let next: number | null = null
  if (source.mode === 'schedule') {
    if (config.timezone) {
      Intl.DateTimeFormat('en', { timeZone: config.timezone }).resolvedOptions()
    }
    next = config.cron
      ? nextAutomationOccurrenceAfter(config.cron, now, now, config.timezone)
      : now + config.intervalMs!
  } else if (source.mode === 'loop') {
    if (Boolean(config.repository) !== Boolean(config.prNumber)) {
      throw new Error('Specify both repository and PR number for a watch')
    }
    next = now
  } else if (source.id === 'builtin:github-stream') {
    if (config.enabled && !config.repository) {
      throw new Error('Select a repository first')
    }
    if (config.intervalMs! < 60000) {
      throw new Error('Poll GitHub at most once a minute')
    }
    next = now
  }
  const health = !config.enabled
    ? 'disabled'
    : !source.defaultTrusted
      ? 'shadow'
      : !config.botId
        ? 'unbound'
        : 'ready'
  return {
    config,
    health,
    cursor: null,
    start: now,
    next: config.enabled && health !== 'unbound' ? next : null,
    rounds: 0
  }
}

export function configureTrigger(
  source: PluginTriggerContribution,
  state: TriggerCheckpoint,
  patch: TriggerPatch,
  now: number,
  hasPull: boolean,
  knownBot: (id: string) => boolean
): TriggerCheckpoint {
  const config = { ...state.config, ...patch }
  if ((patch.botId || config.enabled) && config.botId && !knownBot(config.botId)) {
    throw new Error('Unknown Bot')
  }
  if (!source.defaultTrusted && config.botId) {
    throw new Error('Shadow sources cannot bind a Bot')
  }
  if (patch.intervalMs !== undefined && patch.cron === undefined && source.mode === 'schedule') {
    config.cron = null
  }
  if (
    config.enabled &&
    source.mode === 'stream' &&
    source.transport === 'pull' &&
    source.id !== 'builtin:github-stream' &&
    !hasPull
  ) {
    throw new Error('No pull driver registered for this source')
  }
  const previous = state.config
  const restart =
    config.enabled !== previous.enabled ||
    config.botId !== previous.botId ||
    config.repository !== previous.repository ||
    config.prNumber !== previous.prNumber ||
    config.intervalMs !== previous.intervalMs ||
    (source.mode === 'schedule' &&
      (config.cron !== previous.cron || config.timezone !== previous.timezone)) ||
    (source.mode === 'loop' &&
      (config.maxRounds !== previous.maxRounds ||
        config.budgetMs !== previous.budgetMs ||
        config.backoff !== previous.backoff))
  if (!restart) {
    // An in-flight poll advances this same checkpoint after its await.
    if (Object.keys(patch).some((key) => Reflect.get(config, key) !== Reflect.get(previous, key))) {
      state.config = config
    }
    return state
  }
  const changed = initialCheckpoint(source, config, now)
  if (source.mode === 'stream' && config.repository === state.config.repository) {
    changed.cursor = state.cursor
  }
  return changed
}

export function stopLoop(state: TriggerCheckpoint, reason: string): void {
  state.config.enabled = false
  state.next = null
  state.health = reason
}

export function advanceLoop(state: TriggerCheckpoint, now: number): void {
  const { config, rounds, start } = state
  if (rounds >= config.maxRounds!) {
    return stopLoop(state, 'round limit')
  }
  const deadline = start + config.budgetMs!
  if (now >= deadline) {
    return stopLoop(state, 'budget exhausted')
  }
  state.next = Math.min(
    deadline,
    now + Math.round(config.intervalMs! * (config.backoff ?? 1) ** (rounds - 1))
  )
}

export type TriggerPoll = {
  emit: (event: PluginTriggerEvent) => Promise<void>
  signal: AbortSignal
  now: () => number
  condition?: (signal: AbortSignal) => Promise<boolean>
  pull?: (
    cursor: string | null,
    signal: AbortSignal
  ) => Promise<{ cursor: string; events: PluginTriggerEvent[] }>
}

export async function pollTrigger(
  source: PluginTriggerContribution,
  state: TriggerCheckpoint,
  poll: TriggerPoll
): Promise<void> {
  const { config, start, next } = state
  const now = poll.now()
  if (next === null || now < next || !config.enabled) {
    return
  }
  const emit = async (key: string, payload: Record<string, unknown>): Promise<void> => {
    poll.signal.throwIfAborted()
    await poll.emit({
      source: source.source,
      eventType: source.eventTypes[0]!,
      dedupeKey: key,
      convKey: source.id,
      trusted: source.defaultTrusted === true,
      payload
    })
    state.cursor = key
  }
  state.health = source.defaultTrusted ? 'ready' : 'shadow'
  if (source.mode === 'schedule') {
    const scheduled = config.cron
      ? latestAutomationOccurrenceAtOrBefore(config.cron, start, now, config.timezone)
      : next + Math.floor((now - next) / config.intervalMs!) * config.intervalMs!
    if (scheduled !== null && scheduled >= next) {
      if (now - scheduled <= config.graceMs!) {
        await emit(String(scheduled), { scheduled })
      } else {
        state.health = 'outside grace'
      }
    }
    state.next = config.cron
      ? nextAutomationOccurrenceAfter(config.cron, start, now, config.timezone)
      : (scheduled ?? now) + config.intervalMs!
    return
  }
  if (source.mode === 'loop') {
    const deadline = start + config.budgetMs!
    if (now >= deadline) {
      return stopLoop(state, 'budget exhausted')
    }
    state.rounds++
    const condition =
      poll.condition ??
      (config.repository && config.prNumber
        ? (signal: AbortSignal) => isPullRequestClosed(config.repository!, config.prNumber!, signal)
        : null)
    const done = condition
      ? await condition(AbortSignal.any([poll.signal, AbortSignal.timeout(deadline - now)]))
      : false
    if (poll.now() >= deadline) {
      return stopLoop(state, 'budget exhausted')
    }
    if (!condition || done) {
      await emit(`${start}/${state.rounds}`, {
        round: state.rounds,
        repository: config.repository,
        pr: config.prNumber,
        done
      })
    }
    if (done) {
      return stopLoop(state, 'condition met')
    }
    advanceLoop(state, poll.now())
    return
  }
  const result = await (poll.pull
    ? poll.pull(state.cursor, poll.signal)
    : pollGithub(config.repository!, state.cursor, poll.signal))
  for (const event of result.events) {
    poll.signal.throwIfAborted()
    await poll.emit(event)
  }
  state.cursor = result.cursor
  state.next = poll.now() + (config.intervalMs ?? 60000)
}
