import { randomUUID } from 'node:crypto'
import type {
  TriggerRequest,
  TriggerSnapshot,
  TriggerSourceView,
  TriggerPatch
} from '../../../shared/automations/trigger-management'
import type {
  PluginTriggerContribution,
  PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import { HeadlessPluginTriggerService } from './headless-plugin-trigger-service'
import type { PluginTriggerHostOptions } from './plugin-trigger-host'
import {
  advanceLoop,
  builtinTriggers,
  initialCheckpoint,
  pollTrigger,
  triggerDefaults,
  type TriggerPoll
} from './trigger-scheduler'
import type { TriggerCheckpoint } from './trigger-journal'
import { feishuShadowEvent } from './trigger-streams'

type Driver = Pick<TriggerPoll, 'pull' | 'condition'>
type Registration = {
  source: PluginTriggerContribution
  state: TriggerCheckpoint
  driver: Driver
  controller: AbortController
  timer?: NodeJS.Timeout
}

export class TriggerEngine extends HeadlessPluginTriggerService {
  private readonly registry = new Map<string, Registration>()
  private readonly clock: () => number
  private readonly journal = this.getHost().journal

  constructor(
    options: PluginTriggerHostOptions,
    private readonly bots: () => TriggerSnapshot['bots']
  ) {
    super({ ...options, requireRegisteredSources: true })
    this.clock = options.now ?? Date.now
    for (const source of builtinTriggers) {
      this.install(source, {})
    }
    this.registerBeforeRouterDispatch('source-trust', (event) => {
      const entry = this.registry.get(event.source)
      if (!entry || (event.trusted && !entry.source.defaultTrusted)) {
        return { allow: false, reason: 'Source is not trusted' }
      }
      if (!event.trusted && entry.source.defaultTrusted) {
        return { allow: false, reason: 'Untrusted event' }
      }
      return { allow: true }
    })
    this.registerBeforeExternalAction('bound-bot', (action) =>
      action.kind === 'bot.item' &&
      action.trusted &&
      this.bots().some(({ id }) => id === action.target)
        ? { allow: true }
        : { allow: false, reason: 'Only trusted delivery to a known Bot is permitted' }
    )
  }

  override start(): void {
    if (this.isRunning()) {
      return
    }
    super.start()
    for (const entry of this.registry.values()) {
      this.arm(entry)
    }
  }

  override stop(): void {
    super.stop()
    for (const entry of this.registry.values()) {
      this.cancel(entry)
    }
  }

  override close(): void {
    this.stop()
    super.close()
  }

  registerPlugin(
    pluginKey: string,
    declaration: PluginTriggerContribution,
    driver: Driver = {}
  ): () => void {
    const id = `${pluginKey}/${declaration.id}`
    return this.install({ ...declaration, id, source: id, defaultTrusted: false }, driver)
  }

  private install(source: PluginTriggerContribution, driver: Driver): () => void {
    const state =
      this.journal.load(source.id) ??
      initialCheckpoint(source, triggerDefaults(source), this.clock())
    const remove = this.registerTriggerSource(source)
    const entry = { source, state, driver, controller: new AbortController() }
    this.registry.set(source.id, entry)
    this.arm(entry)
    return () => {
      if (this.registry.get(source.id) !== entry) {
        return
      }
      this.cancel(entry)
      this.registry.delete(source.id)
      this.journal.cancel(source.id)
      remove()
    }
  }

  private cancel(entry: Registration): void {
    clearTimeout(entry.timer)
    entry.controller.abort()
  }

  private arm(entry: Registration): void {
    if (!this.isRunning() || !entry.state.config.enabled) {
      return
    }
    if (entry.controller.signal.aborted) {
      entry.controller = new AbortController()
    }
    if (entry.driver.pull && entry.state.next === null) {
      entry.state.next = this.clock()
    }
    const next = entry.state.next
    if (next === null) {
      return
    }
    entry.timer = setTimeout(
      () => {
        void this.tick(entry).catch((error: unknown) =>
          console.error('[triggers] checkpoint failed', error)
        )
      },
      Math.max(0, Math.min(next - this.clock(), 2147483647))
    )
    entry.timer.unref?.()
  }

  private async tick(entry: Registration): Promise<void> {
    const { source, state, controller, driver } = entry
    const { signal } = controller
    try {
      await pollTrigger(source, state, {
        ...driver,
        signal,
        now: this.clock,
        emit: async (event) => {
          if (event.source !== source.source) {
            throw new Error('Unexpected trigger source')
          }
          const result = await this.submit(entry, event, false)
          if (!result.accepted && !result.duplicate) {
            throw new Error(result.reason)
          }
        }
      })
    } catch (error) {
      if (signal.aborted) {
        return
      }
      state.health = error instanceof Error ? error.message : String(error)
      if (source.mode === 'loop') {
        advanceLoop(state, this.clock())
      } else {
        state.next = this.clock() + Math.max(60000, state.config.intervalMs ?? 0)
      }
    }
    if (signal.aborted) {
      return
    }
    this.journal.save(source.id, state)
    this.arm(entry)
  }

  private submit(entry: Registration, event: PluginTriggerEvent, dryRun: boolean) {
    const {
      source,
      state: { config }
    } = entry
    if (!dryRun && !config.enabled) {
      throw new Error('Enable this trigger first')
    }
    if (!dryRun && source.defaultTrusted && !config.botId) {
      throw new Error('Bind a Bot first')
    }
    return this.ingest(event, {
      debounceMs: config.debounceMs,
      maxWaitMs: config.maxWaitMs,
      target: config.botId ?? undefined,
      shadow: !source.defaultTrusted,
      dryRun
    })
  }

  async push(id: string, event: PluginTriggerEvent, cursor?: string) {
    const entry = this.registry.get(id)
    if (
      !entry ||
      entry.source.defaultTrusted ||
      entry.source.mode === 'schedule' ||
      entry.source.mode === 'loop' ||
      entry.source.transport === 'pull'
    ) {
      throw new Error('Expected a push stream')
    }
    const { signal } = entry.controller
    const result = await this.submit(entry, { ...event, source: id, trusted: false }, false)
    if (cursor !== undefined && (result.accepted || result.duplicate) && !signal.aborted) {
      entry.state.cursor = cursor
      this.journal.save(id, entry.state)
    }
    return result
  }

  private configure(entry: Registration, patch: TriggerPatch): void {
    const { source, state } = entry
    const config = { ...state.config, ...patch }
    if (
      (patch.botId || config.enabled) &&
      config.botId &&
      !this.bots().some(({ id }) => id === config.botId)
    ) {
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
      !entry.driver.pull
    ) {
      throw new Error('No pull driver registered for this source')
    }
    const changed = initialCheckpoint(source, config, this.clock())
    if (source.mode === 'stream' && config.repository === state.config.repository) {
      changed.cursor = state.cursor
    }
    this.journal.save(source.id, changed)
    this.cancel(entry)
    this.journal.cancel(source.id)
    entry.state = changed
    this.arm(entry)
  }

  private async test(
    entry: Registration,
    dryRun: boolean,
    key: string = randomUUID()
  ): Promise<string> {
    const { source } = entry
    const convKey = `test/${dryRun ? 'preview' : 'live'}/${key}`
    let accepted = 0
    for (const index of [1, 1, 2]) {
      const dedupeKey = `${convKey}/${index}`
      const event =
        source.id === 'builtin:feishu-stream'
          ? feishuShadowEvent(dedupeKey, convKey, 'Test event')
          : {
              source: source.source,
              eventType: source.eventTypes[0]!,
              convKey,
              dedupeKey,
              trusted: source.defaultTrusted === true,
              payload: { test: index }
            }
      const result = await this.submit(entry, event, dryRun)
      if (result.accepted) {
        accepted++
      } else if (!result.duplicate) {
        throw new Error(result.reason)
      }
    }
    return `${accepted} accepted · ${3 - accepted} duplicate`
  }

  async manage(request: TriggerRequest): Promise<TriggerSnapshot> {
    let result: string | undefined
    if (request.op !== 'list') {
      const entry = this.registry.get(request.id)
      if (!entry) {
        throw new Error('Unknown trigger')
      }
      if (request.op === 'configure') {
        this.configure(entry, request.patch)
      } else {
        result = await this.test(entry, request.dryRun, request.key)
      }
    }
    const sources = Array.from(this.registry.values(), ({ source, state }): TriggerSourceView => ({
      id: source.id,
      mode: source.mode ?? 'stream',
      description: source.description,
      enabled: state.config.enabled === true,
      shadow: !source.defaultTrusted,
      config: { ...state.config },
      health: state.health,
      cursor: state.cursor,
      lastAt: this.journal.lastAt(source.id)
    }))
    return { sources, bots: this.bots(), history: this.journal.history(), result }
  }
}
