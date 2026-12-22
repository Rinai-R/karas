import { injectTestEvents } from './trigger-test-events'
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
  configureTrigger,
  builtinTriggers,
  initialCheckpoint,
  pollTrigger,
  triggerDefaults,
  type TriggerPoll
} from './trigger-scheduler'
import type { TriggerCheckpoint } from './trigger-journal'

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
  private restored?: Map<string, TriggerCheckpoint>
  private readonly ready: Promise<void>

  constructor(
    options: PluginTriggerHostOptions,
    private readonly bots: () => TriggerSnapshot['bots']
  ) {
    super({ ...options, requireRegisteredSources: true })
    this.clock = options.now ?? Date.now
    this.ready = this.journal.call('checkpoints').then((saved) => {
      this.restored = saved
      for (const entry of this.registry.values()) {
        entry.state = saved.get(entry.source.id) ?? entry.state
        this.arm(entry)
      }
    })
    void this.ready.catch((error: unknown) => {
      if (this.isRunning()) {
        console.error('[triggers] recovery failed', error)
      }
    })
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

  checkpoint(id: string): TriggerCheckpoint | undefined {
    return this.registry.get(id)?.state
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
      this.restored?.get(source.id) ??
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
      this.restored?.set(source.id, entry.state)
      void this.journal
        .call('cancel', source.id)
        .catch((error: unknown) => console.warn('[triggers] cancel failed', error))
      remove()
    }
  }

  private cancel(entry: Registration): void {
    clearTimeout(entry.timer)
    entry.controller.abort()
  }

  private arm(entry: Registration): void {
    if (!this.restored || !this.isRunning() || !entry.state.config.enabled) {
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
    await this.journal.call('save', source.id, state)
    if (!signal.aborted) {
      this.arm(entry)
    }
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
    await this.ready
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
      await this.journal.call('save', id, entry.state)
    }
    return result
  }

  private async configure(entry: Registration, patch: TriggerPatch): Promise<void> {
    const { source, state } = entry
    const previous = state.config
    const changed = configureTrigger(
      source,
      state,
      patch,
      this.clock(),
      !!entry.driver.pull,
      (botId) => this.bots().some(({ id }) => id === botId)
    )
    if (changed === state) {
      return this.journal.saveEdit(source.id, state, previous)
    }
    const config = changed.config
    const cancelPending =
      !config.enabled ||
      config.botId !== previous.botId ||
      config.repository !== previous.repository ||
      config.prNumber !== previous.prNumber
    this.cancel(entry)
    entry.state = changed
    try {
      await this.journal.call(cancelPending ? 'cancelAndSave' : 'save', source.id, changed)
    } catch (error) {
      if (entry.state === changed) {
        entry.state = state
        this.arm(entry)
      }
      throw error
    }
    if (entry.state === changed && this.registry.get(source.id) === entry) {
      this.arm(entry)
    }
  }

  async manage(request: TriggerRequest): Promise<TriggerSnapshot> {
    await this.ready
    let result: string | undefined
    if (request.op !== 'list') {
      const entry = this.registry.get(request.id)
      if (!entry) {
        throw new Error('Unknown trigger')
      }
      if (request.op === 'configure') {
        await this.configure(entry, request.patch)
      } else {
        result = await injectTestEvents(
          entry.source,
          (event) => this.submit(entry, event, request.dryRun),
          request.dryRun,
          request.key
        )
      }
    }
    const { last, history } = await this.journal.call('activity')
    const sources = Array.from(this.registry.values(), ({ source, state }): TriggerSourceView => ({
      id: source.id,
      mode: source.mode ?? 'stream',
      description: source.description,
      enabled: state.config.enabled === true,
      shadow: !source.defaultTrusted,
      config: { ...state.config },
      health: state.health,
      cursor: state.cursor,
      lastAt: last.get(source.id) ?? null
    }))
    return { sources, bots: this.bots(), history, result }
  }
}
