import { TriggerGuards, errorMessage } from './trigger-guards'
import { TriggerJournal, type BatchPolicy, type TriggerBatch } from './trigger-journal'
import {
  pluginTriggerEventSchema,
  type PluginGuardDecision,
  type PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'

export type PluginTriggerEgressAction = {
  kind: string
  trusted?: boolean
  target: string
  convKey?: string
  payload: Record<string, unknown>
}

export type PluginBeforeRouterDispatchHook = (
  event: PluginTriggerEvent
) => PluginGuardDecision | Promise<PluginGuardDecision>

export type PluginBeforeExternalActionHook = (
  action: PluginTriggerEgressAction
) => PluginGuardDecision | Promise<PluginGuardDecision>

export type PluginTriggerRouterDispatch = (
  event: PluginTriggerEvent,
  batch: TriggerBatch
) => void | Promise<void>

export type PluginTriggerIngestResult =
  | { accepted: true; event: PluginTriggerEvent }
  | { accepted: false; duplicate: true; dedupeKey: string }
  | { accepted: false; duplicate?: false; invalid: true; reason: string }
  | { accepted: false; duplicate?: false; blockedBy: string; reason: string; code?: string }

export type PluginTriggerEgressResult =
  | { allow: true }
  | { allow: false; blockedBy: string; reason: string; code?: string }

export type PluginTriggerHostOptions = {
  dbPath?: string
  allowBatch?: (
    event: PluginTriggerEvent,
    policy: BatchPolicy,
    stage: 'ingest' | 'deliver'
  ) => boolean
  onDispatch?: PluginTriggerRouterDispatch
  now?: () => number
}

/** The Item is durable, but its inbox write must resume under the same batch uid. */
export class TriggerInboxWriteError extends Error {}

export class PluginTriggerHost extends TriggerGuards {
  private draining?: Promise<void>
  private drainRequested = false
  private deadline = Infinity
  readonly journal: TriggerJournal
  private timer?: NodeJS.Timeout
  private active = true
  private closed = false
  private readonly onDispatch?: PluginTriggerRouterDispatch
  private readonly allowBatch?: PluginTriggerHostOptions['allowBatch']
  private readonly now: () => number
  constructor(options: PluginTriggerHostOptions = {}) {
    super()
    this.onDispatch = options.onDispatch
    this.allowBatch = options.allowBatch
    this.now = options.now ?? (() => Date.now())
    this.journal = new TriggerJournal(options.dbPath ?? '')
  }

  async ingestEvent(
    rawEvent: unknown,
    policy: BatchPolicy = {}
  ): Promise<PluginTriggerIngestResult> {
    const parsed = pluginTriggerEventSchema.safeParse(rawEvent)
    if (!parsed.success) {
      return {
        accepted: false,
        invalid: true,
        reason:
          parsed.error.issues.map((issue) => issue.message).join('; ') || 'Invalid trigger event'
      }
    }

    const receivedAt = parsed.data.receivedAt ?? this.now()
    const event: PluginTriggerEvent = {
      ...parsed.data,
      receivedAt
    }

    const refusal = await this.guard(event)
    if (refusal) {
      return refusal
    }
    if (!this.active) {
      return { accepted: false, blockedBy: 'host', reason: 'Trigger host stopped' }
    }
    if (this.allowBatch && !this.allowBatch(event, policy, 'ingest')) {
      return { accepted: false, blockedBy: 'host', reason: 'Trigger binding changed' }
    }
    const queued = await this.journal.call('enqueue', event, policy, this.now())
    if (!queued) {
      return { accepted: false, duplicate: true, dedupeKey: event.dedupeKey }
    }
    if (policy.debounceMs) {
      this.schedule(queued.due)
    } else {
      await this.deliver(queued.id)
    }
    return { accepted: true, event }
  }

  // The automation run ledger owns occurrence claims, including retryable waits.
  async routeAutomation<T>(event: PluginTriggerEvent, launch: () => Promise<T>): Promise<T | null> {
    const refusal = await this.guard(event)
    if (!this.active) {
      return null
    }
    if (refusal) {
      await this.journal.call(
        'record',
        event.source,
        event.convKey,
        this.now(),
        'blocked',
        refusal.reason
      )
      return null
    }
    const result = await launch()
    if (!this.closed && result !== null) {
      await this.journal.call(
        'record',
        event.source,
        event.convKey,
        this.now(),
        'evaluated',
        event.eventType
      )
    }
    return result
  }

  pause(): void {
    this.active = false
    this.deadline = Infinity
    clearTimeout(this.timer)
  }

  resume(): void {
    if (this.closed) {
      return
    }
    this.active = true
    void this.journal.call('nextDue').then(
      (due) => this.schedule(due),
      (error) => {
        if (this.active) {
          console.error('[triggers] resume failed', error)
        }
      }
    )
  }

  private schedule(due: number | null): void {
    if (!this.active || due === null || due >= this.deadline) {
      return
    }
    clearTimeout(this.timer)
    this.deadline = due
    this.timer = setTimeout(
      () => {
        this.deadline = Infinity
        void this.flush().catch((error: unknown) => {
          if (this.active) {
            console.error('[triggers] batch failed', error)
          }
        })
      },
      Math.max(0, due - this.now())
    )
    this.timer.unref?.()
  }

  flush(): Promise<void> {
    this.drainRequested = true
    this.draining ??= this.drain()
    return this.draining
  }

  private async drain(): Promise<void> {
    try {
      while (this.drainRequested && this.active) {
        this.drainRequested = false
        await this.deliver()
      }
    } finally {
      this.draining = undefined
    }
  }

  private async deliver(only?: number): Promise<void> {
    while (this.active) {
      const claim = await this.journal.call('claim', this.now(), only)
      if (!claim) {
        break
      }
      const { id, batch } = claim
      const { policy, events } = batch
      const first = events[0]!
      try {
        if (only === undefined) {
          for (const event of events) {
            const denied = await this.guard(event)
            if (denied) {
              throw new Error(denied.reason)
            }
          }
        }
        if (!this.active) {
          return
        }
        if (policy.dryRun || policy.shadow) {
          await this.journal.call('finish', id, batch.uid, policy.dryRun ? 'dry-run' : 'shadow')
          continue
        }
        if (policy.target) {
          const action = await this.evaluateEgressAction({
            kind: 'bot.item',
            target: policy.target,
            convKey: first.convKey,
            trusted: events.every((event) => event.trusted),
            payload: { count: events.length }
          })
          if (!this.active) {
            return
          }
          if (!action.allow) {
            await this.journal.call('finish', id, batch.uid, 'blocked', action.reason)
            continue
          }
        }
        // A binding can be revoked while a router or egress guard is awaiting a decision.
        if (this.allowBatch && !this.allowBatch(first, policy, 'deliver')) {
          await this.journal.call('finish', id, batch.uid, 'cancelled')
          continue
        }
        await this.onDispatch?.(first, batch)
        if (!this.closed) {
          await this.journal.call(
            'finish',
            id,
            batch.uid,
            this.onDispatch ? 'delivered' : 'received',
            policy.target ? batch.uid : undefined
          )
        }
      } catch (error) {
        if (error instanceof TriggerInboxWriteError && !this.closed) {
          // Keep the leased batch intact. The next claim rechecks its guards and binding.
          this.schedule(await this.journal.call('nextDue'))
        } else if (!this.closed) {
          await this.journal.call('finish', id, batch.uid, 'failed', errorMessage(error))
        }
        if (only !== undefined) {
          throw error
        }
      }
    }
    if (this.active && only === undefined) {
      this.schedule(await this.journal.call('nextDue'))
    }
  }

  close(): void {
    if (this.closed) {
      return
    }
    this.closed = true
    this.pause()
    this.journal.close()
  }
}
