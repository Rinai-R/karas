import { isDeepStrictEqual } from 'node:util'
import {
  DEFAULT_TRIGGER_PULL_INTERVAL_MS,
  validateTriggerConfig,
  type TriggerPatch,
  type TriggerTemplate
} from '../../../shared/automations/trigger-management'
import {
  latestAutomationOccurrenceAtOrBefore,
  nextAutomationOccurrenceAfter
} from '../../../shared/automations/scheduling/automation-schedule-occurrences'
import type { PluginTriggerEvent } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { TriggerCheckpoint } from './trigger-journal'
import { isPullRequestClosed, pollGithub } from './trigger-streams'

export function initialCheckpoint(
  source: TriggerTemplate,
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
    if (source.id === 'builtin:loop' && Boolean(config.repository) !== Boolean(config.prNumber)) {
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
  } else if (source.transport === 'pull') {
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
  source: TriggerTemplate,
  state: TriggerCheckpoint,
  patch: TriggerPatch,
  now: number,
  hasPull: boolean,
  knownBot: (id: string) => boolean
): TriggerCheckpoint {
  const previous = state.config
  const config = { ...previous, ...patch }
  if (source.mode === 'loop' && source.id !== 'builtin:loop') {
    if (patch.repository != null || patch.prNumber != null) {
      throw new Error('Only builtin:loop supports --repo and --pr watches')
    }
    // Older versions accepted a watch but never evaluated it. Require explicit repair.
    if (config.repository != null || config.prNumber != null) {
      if (config.enabled) {
        throw new Error('Clear the unsupported PR watch before enabling this plugin loop')
      }
      delete config.repository
      delete config.prNumber
    }
  }
  if (source.configFields || config.pluginConfig !== undefined) {
    const validated = validateTriggerConfig(source, config.pluginConfig, !!config.enabled)
    config.pluginConfig = isDeepStrictEqual(validated, previous.pluginConfig)
      ? previous.pluginConfig
      : validated
  }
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
    (source.mode === 'stream' || source.mode === undefined) &&
    source.transport === 'pull' &&
    source.id !== 'builtin:github-stream' &&
    !hasPull
  ) {
    throw new Error('No pull driver registered for this source')
  }
  const restart =
    config.enabled !== previous.enabled ||
    config.pluginConfig !== previous.pluginConfig ||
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
  if (
    (source.mode === 'stream' || source.mode === undefined) &&
    config.repository === previous.repository &&
    (source.id === 'builtin:github-stream' || config.pluginConfig === previous.pluginConfig)
  ) {
    changed.cursor = state.cursor
  }
  changed.instance = state.instance
  changed.binding = state.binding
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
  instanceId?: string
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
  source: TriggerTemplate,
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
      source: poll.instanceId ?? source.source,
      eventType: source.eventTypes[0]!,
      dedupeKey: key,
      convKey: poll.instanceId ?? source.id,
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
      (source.id === 'builtin:loop' && config.repository && config.prNumber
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
  let result: { cursor: string; events: PluginTriggerEvent[] }
  if (source.id === 'builtin:github-stream') {
    const selected = config.pluginConfig?.events
    result = await pollGithub(
      config.repository!,
      state.cursor,
      poll.signal,
      poll.instanceId,
      Array.isArray(selected) ? selected : undefined
    )
  } else if (poll.pull) {
    result = await poll.pull(state.cursor, poll.signal)
  } else {
    throw new Error('No pull driver registered for this source')
  }
  for (const event of result.events) {
    poll.signal.throwIfAborted()
    await poll.emit(event)
  }
  poll.signal.throwIfAborted()
  state.cursor = result.cursor
  state.next = poll.now() + (config.intervalMs ?? DEFAULT_TRIGGER_PULL_INTERVAL_MS)
}
