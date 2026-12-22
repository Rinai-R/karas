import { DatabaseSync } from 'node:sqlite'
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
  db?: DatabaseSync
  dbPath?: string
  onDispatch?: PluginTriggerRouterDispatch
  now?: () => number
}

type RegisteredHook<T> = {
  id: string
  hook: T
}

function errorMessage(error: unknown): string {
  if (error instanceof Error && error.message.length > 0) {
    return error.message
  }
  return String(error)
}

export class PluginTriggerHost {
  private readonly db: DatabaseSync
  private readonly ownsDb: boolean
  readonly journal: TriggerJournal
  private timer?: NodeJS.Timeout
  private active = true
  private closed = false
  private readonly onDispatch?: PluginTriggerRouterDispatch
  private readonly now: () => number
  private readonly beforeRouterDispatchHooks: RegisteredHook<PluginBeforeRouterDispatchHook>[] = []
  private readonly beforeExternalActionHooks: RegisteredHook<PluginBeforeExternalActionHook>[] = []

  constructor(options: PluginTriggerHostOptions = {}) {
    if (options.db) {
      this.db = options.db
      this.ownsDb = false
    } else {
      this.db = new DatabaseSync(options.dbPath ?? '')
      this.ownsDb = true
    }

    this.onDispatch = options.onDispatch
    this.now = options.now ?? (() => Date.now())

    this.journal = new TriggerJournal(this.db)
  }

  registerBeforeRouterDispatch(id: string, hook: PluginBeforeRouterDispatchHook): () => void {
    const entry: RegisteredHook<PluginBeforeRouterDispatchHook> = { id, hook }
    this.beforeRouterDispatchHooks.push(entry)
    return () => {
      const idx = this.beforeRouterDispatchHooks.indexOf(entry)
      if (idx !== -1) {
        this.beforeRouterDispatchHooks.splice(idx, 1)
      }
    }
  }

  registerBeforeExternalAction(id: string, hook: PluginBeforeExternalActionHook): () => void {
    const entry: RegisteredHook<PluginBeforeExternalActionHook> = { id, hook }
    this.beforeExternalActionHooks.push(entry)
    return () => {
      const idx = this.beforeExternalActionHooks.indexOf(entry)
      if (idx !== -1) {
        this.beforeExternalActionHooks.splice(idx, 1)
      }
    }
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
    const id = this.journal.enqueue(event, policy, this.now())
    if (id === null) {
      return { accepted: false, duplicate: true, dedupeKey: event.dedupeKey }
    }
    if (policy.debounceMs) {
      this.resume()
    } else {
      await this.flush(id)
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
      this.journal.record(event.source, event.convKey, this.now(), 'blocked', refusal.reason)
      return null
    }
    const result = await launch()
    if (!this.closed && result !== null) {
      this.journal.record(event.source, event.convKey, this.now(), 'evaluated', event.eventType)
    }
    return result
  }

  private async guard(
    event: PluginTriggerEvent
  ): Promise<Extract<PluginTriggerIngestResult, { blockedBy: string }> | null> {
    for (const { id, hook } of this.beforeRouterDispatchHooks.slice()) {
      try {
        const decision = await hook(event)
        if (!decision || decision.allow !== true) {
          return {
            accepted: false,
            blockedBy: id,
            reason: decision && 'reason' in decision ? decision.reason : 'Blocked by router guard',
            code: decision && 'code' in decision ? decision.code : undefined
          }
        }
      } catch (error) {
        return {
          accepted: false,
          blockedBy: id,
          reason: errorMessage(error),
          code: 'guard_error'
        }
      }
    }

    return null
  }

  pause(): void {
    this.active = false
    clearTimeout(this.timer)
  }

  resume(): void {
    if (this.closed) {
      return
    }
    this.active = true
    clearTimeout(this.timer)
    const due = this.journal.nextDue()
    if (due === null) {
      return
    }
    this.timer = setTimeout(
      () => {
        void this.flush().catch((error: unknown) => console.error('[triggers] batch failed', error))
      },
      Math.max(0, due - this.now())
    )
    this.timer.unref?.()
  }

  async flush(only?: number): Promise<void> {
    while (this.active) {
      const claim = this.journal.claim(this.now(), only)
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
          this.journal.finish(id, policy.dryRun ? 'dry-run' : 'shadow')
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
            this.journal.finish(id, 'blocked', action.reason)
            continue
          }
        }
        await this.onDispatch?.(first, batch)
        if (!this.closed) {
          this.journal.finish(
            id,
            this.onDispatch ? 'delivered' : 'received',
            policy.target ? batch.uid : undefined
          )
        }
      } catch (error) {
        if (!this.closed) {
          this.journal.finish(id, 'failed', errorMessage(error))
        }
        if (only !== undefined) {
          throw error
        }
      }
    }
    if (this.active) {
      this.resume()
    }
  }

  async evaluateEgressAction(
    action: PluginTriggerEgressAction
  ): Promise<PluginTriggerEgressResult> {
    if (action.trusted === false) {
      return {
        allow: false,
        blockedBy: 'trust',
        reason: 'Untrusted events cannot perform external actions'
      }
    }
    for (const { id, hook } of this.beforeExternalActionHooks.slice()) {
      try {
        const decision = await hook(action)
        if (!decision || decision.allow !== true) {
          return {
            allow: false,
            blockedBy: id,
            reason: decision && 'reason' in decision ? decision.reason : 'Blocked by egress guard',
            code: decision && 'code' in decision ? decision.code : undefined
          }
        }
      } catch (error) {
        return {
          allow: false,
          blockedBy: id,
          reason: errorMessage(error),
          code: 'guard_error'
        }
      }
    }

    return { allow: true }
  }

  close(): void {
    if (this.closed) {
      return
    }
    this.closed = true
    this.pause()
    if (this.ownsDb) {
      this.db.close()
    }
  }
}
