import { DatabaseSync, type StatementSync } from 'node:sqlite'
import {
  pluginTriggerEventSchema,
  type PluginGuardDecision,
  type PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'

export type PluginTriggerEgressAction = {
  kind: string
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

export type PluginTriggerRouterDispatch = (event: PluginTriggerEvent) => void | Promise<void>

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
  private readonly insertSeenStmt: StatementSync
  private readonly onDispatch?: PluginTriggerRouterDispatch
  private readonly now: () => number
  private readonly beforeRouterDispatchHooks: RegisteredHook<PluginBeforeRouterDispatchHook>[] = []
  private readonly beforeExternalActionHooks: RegisteredHook<PluginBeforeExternalActionHook>[] = []

  constructor(options: PluginTriggerHostOptions = {}) {
    if (options.db) {
      this.db = options.db
      this.ownsDb = false
    } else {
      this.db = new DatabaseSync(options.dbPath ?? ':memory:')
      this.ownsDb = true
    }

    this.onDispatch = options.onDispatch
    this.now = options.now ?? (() => Date.now())

    this.db.exec(`
      CREATE TABLE IF NOT EXISTS plugin_trigger_seen (
        dedupe_key TEXT PRIMARY KEY,
        source TEXT NOT NULL,
        seen_at INTEGER NOT NULL
      )
    `)

    this.insertSeenStmt = this.db.prepare(
      'INSERT OR IGNORE INTO plugin_trigger_seen (dedupe_key, source, seen_at) VALUES (?, ?, ?)'
    )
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

  async ingestEvent(rawEvent: unknown): Promise<PluginTriggerIngestResult> {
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

    const insertResult = this.insertSeenStmt.run(event.dedupeKey, event.source, receivedAt)
    if (Number(insertResult.changes) === 0) {
      return {
        accepted: false,
        duplicate: true,
        dedupeKey: event.dedupeKey
      }
    }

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

    if (this.onDispatch) {
      await this.onDispatch(event)
    }

    return { accepted: true, event }
  }

  async evaluateEgressAction(
    action: PluginTriggerEgressAction
  ): Promise<PluginTriggerEgressResult> {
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
    if (this.ownsDb) {
      this.db.close()
    }
  }
}
