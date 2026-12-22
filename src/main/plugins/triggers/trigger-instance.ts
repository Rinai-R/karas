import { randomUUID } from 'node:crypto'
import type { TriggerPatch, TriggerTemplate } from '../../../shared/automations/trigger-management'
import type {
  PluginTriggerContribution,
  PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { HeadlessPluginTriggerService } from './headless-plugin-trigger-service'
import type { PluginTriggerIngestResult } from './plugin-trigger-host'
import { errorMessage } from './trigger-guards'
import type { BatchPolicy, TriggerCheckpoint } from './trigger-journal'
import { advanceLoop, configureTrigger, pollTrigger } from './trigger-scheduler'
import { injectTestEvents } from './trigger-test-events'

type DriverArgs = [
  contributionId: string,
  instanceId: string,
  config: NonNullable<TriggerPatch['pluginConfig']>,
  cursor: string | null,
  signal: AbortSignal
]

export type PluginTriggerDriver = {
  pull?: (...args: DriverArgs) => Promise<{ cursor: string; events: PluginTriggerEvent[] }>
  startPush?: (...args: DriverArgs) => Promise<void>
}

export type TriggerDefinition = {
  contribution: PluginTriggerContribution
  template: TriggerTemplate
  driver?: PluginTriggerDriver
}

export function isPush(template: TriggerTemplate): boolean {
  return (
    (template.mode === 'stream' || template.mode === undefined) && template.transport !== 'pull'
  )
}

export class TriggerInstance {
  private controller = new AbortController()
  private timer?: NodeJS.Timeout
  private readonly unregister: () => void
  private attached = true

  constructor(
    readonly id: string,
    readonly definition: TriggerDefinition,
    public state: TriggerCheckpoint,
    private readonly service: HeadlessPluginTriggerService,
    private readonly clock: () => number
  ) {
    this.unregister = service.registerTriggerSource({ ...definition.contribution, id, source: id })
  }

  private get journal() {
    return this.service.getHost().journal
  }

  detach(): void {
    this.attached = false
    this.stop()
    this.unregister()
  }

  stop(): void {
    clearTimeout(this.timer)
    this.controller.abort()
  }

  start(): void {
    if (!this.attached || !this.service.isRunning() || !this.state.config.enabled) {
      return
    }
    if (this.controller.signal.aborted) {
      this.controller = new AbortController()
    }
    const { template, driver } = this.definition
    if (isPush(template)) {
      if (driver?.startPush) {
        void this.subscribe(driver.startPush)
      }
      return
    }
    if (this.state.next === null) {
      return
    }
    this.timer = setTimeout(
      () => {
        void this.tick().catch((error: unknown) => {
          if (this.service.isRunning()) {
            console.error('[triggers] checkpoint failed', error)
          }
        })
      },
      Math.max(0, Math.min(this.state.next - this.clock(), 2147483647))
    )
    this.timer.unref?.()
  }

  private async subscribe(startPush: NonNullable<PluginTriggerDriver['startPush']>): Promise<void> {
    const { signal } = this.controller
    const { state } = this
    state.health = 'shadow'
    try {
      await startPush(
        this.definition.contribution.id,
        this.id,
        state.config.pluginConfig ?? {},
        state.cursor,
        signal
      )
    } catch (error) {
      if (!signal.aborted) {
        state.health = errorMessage(error)
        this.timer = setTimeout(() => this.start(), 60000)
        this.timer.unref?.()
      }
    }
  }

  private async tick(): Promise<void> {
    const { state, controller, definition } = this
    const { signal } = controller
    const { template, contribution } = definition
    const pull = definition.driver?.pull
    try {
      await pollTrigger(template, state, {
        instanceId: this.id,
        signal,
        now: this.clock,
        pull:
          pull &&
          ((cursor, abort) =>
            pull(contribution.id, this.id, state.config.pluginConfig ?? {}, cursor, abort)),
        emit: async (event) => {
          const result = await this.submit(event, false)
          if (!result.accepted && !result.duplicate) {
            throw new Error(result.reason)
          }
        }
      })
    } catch (error) {
      if (signal.aborted) {
        return
      }
      state.health = errorMessage(error)
      if (template.mode === 'loop') {
        advanceLoop(state, this.clock())
      } else {
        state.next = this.clock() + Math.max(60000, state.config.intervalMs ?? 0)
      }
    }
    if (signal.aborted) {
      return
    }
    await this.journal.call('save', this.id, state)
    if (!signal.aborted) {
      this.start()
    }
  }

  allows(event: PluginTriggerEvent, policy: BatchPolicy, stage: 'ingest' | 'deliver'): boolean {
    const { template } = this.definition
    const { config, binding, health } = this.state
    if (
      !this.attached ||
      binding !== policy.binding ||
      !template.eventTypes.includes(event.eventType)
    ) {
      return false
    }
    // A loop may have stopped after enqueueing its final round.
    const finalRound = stage === 'deliver' && template.mode === 'loop' && health !== 'disabled'
    if (!config.enabled && !policy.dryRun && !finalRound) {
      return false
    }
    if (!template.defaultTrusted) {
      return !event.trusted && policy.shadow === true && !policy.target
    }
    return event.trusted && (!!policy.dryRun || (!!config.botId && policy.target === config.botId))
  }

  private submit(event: PluginTriggerEvent, dryRun: boolean): Promise<PluginTriggerIngestResult> {
    const { template } = this.definition
    const { config, binding } = this.state
    if (!this.attached || (!dryRun && !config.enabled)) {
      throw new Error('Enable this trigger first')
    }
    if (!dryRun && this.controller.signal.aborted) {
      throw new Error('Trigger binding changed')
    }
    if (!dryRun && template.defaultTrusted && !config.botId) {
      throw new Error('Bind a Bot first')
    }
    const input = template.defaultTrusted ? event : { ...event, source: this.id, trusted: false }
    if (input.source !== this.id) {
      throw new Error('Unexpected trigger source')
    }
    return this.service.ingest(input, {
      binding,
      debounceMs: config.debounceMs,
      maxWaitMs: config.maxWaitMs,
      target: config.botId ?? undefined,
      shadow: !template.defaultTrusted,
      dryRun
    })
  }

  test(dryRun: boolean, key?: string): Promise<string> {
    const { binding } = this.state
    return injectTestEvents(
      this.definition.template,
      (event) => {
        if (!this.attached || this.state.binding !== binding) {
          throw new Error('Trigger binding changed')
        }
        return this.submit(event, dryRun)
      },
      dryRun,
      key,
      this.id
    )
  }

  async push(event: PluginTriggerEvent, cursor?: string): Promise<PluginTriggerIngestResult> {
    const { signal } = this.controller
    const { template } = this.definition
    if (!isPush(template) || template.defaultTrusted) {
      throw new Error('Expected a push stream')
    }
    const result = await this.submit(event, false)
    if (cursor !== undefined && (result.accepted || result.duplicate) && !signal.aborted) {
      this.state.cursor = cursor
      await this.journal.call('save', this.id, this.state)
    }
    return result
  }

  async configure(patch: TriggerPatch, knownBot: (id: string) => boolean): Promise<void> {
    const { state, definition } = this
    const previous = state.config
    const changed = configureTrigger(
      definition.template,
      state,
      patch,
      this.clock(),
      !!definition.driver?.pull,
      knownBot
    )
    if (changed === state) {
      return this.journal.saveEdit(this.id, state, previous)
    }
    const config = changed.config
    const cancelPending =
      !config.enabled ||
      config.botId !== previous.botId ||
      config.repository !== previous.repository ||
      config.prNumber !== previous.prNumber ||
      config.pluginConfig !== previous.pluginConfig
    if (cancelPending) {
      changed.binding = randomUUID()
    }
    this.stop()
    this.state = changed
    try {
      await this.journal.call(cancelPending ? 'cancelAndSave' : 'save', this.id, changed)
    } catch (error) {
      if (this.state === changed) {
        this.state = state
        this.start()
      }
      throw error
    }
    if (this.state === changed) {
      this.start()
    }
  }
}
