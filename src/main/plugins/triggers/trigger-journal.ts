import { randomUUID } from 'node:crypto'
import type { DatabaseSync } from 'node:sqlite'
import type { TriggerHistory, TriggerPatch } from '../../../shared/automations/trigger-management'
import type { PluginTriggerEvent } from '../../../shared/plugins/contributions/plugin-trigger-contribution'

export type TriggerCheckpoint = {
  config: TriggerPatch
  cursor: string | null
  health: string
  start: number
  next: number | null
  rounds: number
}
export type BatchPolicy = {
  debounceMs?: number
  maxWaitMs?: number
  target?: string
  dryRun?: boolean
  shadow?: boolean
}
export type TriggerBatch = {
  uid: string
  events: PluginTriggerEvent[]
  policy: BatchPolicy
}

const retention = 7 * 86400000

export class TriggerJournal {
  constructor(private readonly db: DatabaseSync) {
    db.exec(`
      PRAGMA busy_timeout = 3000;
      CREATE TABLE IF NOT EXISTS plugin_trigger_seen (
        dedupe_key TEXT PRIMARY KEY, source TEXT NOT NULL, seen_at INTEGER NOT NULL
      );
      CREATE INDEX IF NOT EXISTS trigger_expiry ON plugin_trigger_seen(seen_at);
      CREATE TABLE IF NOT EXISTS plugin_trigger_cursors (source TEXT PRIMARY KEY, state TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS plugin_trigger_batches (
        id INTEGER PRIMARY KEY, source TEXT NOT NULL, convKey TEXT NOT NULL,
        count INTEGER NOT NULL, at INTEGER NOT NULL, status TEXT NOT NULL, detail TEXT,
        lane TEXT, due INTEGER, data TEXT
      );
      CREATE INDEX IF NOT EXISTS trigger_due ON plugin_trigger_batches(status,due);
      CREATE INDEX IF NOT EXISTS trigger_lane ON plugin_trigger_batches(lane);
      CREATE INDEX IF NOT EXISTS trigger_recent ON plugin_trigger_batches(source,at)
    `)
  }

  load(source: string): TriggerCheckpoint | undefined {
    const row = this.db
      .prepare('SELECT state FROM plugin_trigger_cursors WHERE source=?')
      .get(source)
    if (row) {
      return JSON.parse(String(row.state))
    }
    return undefined
  }

  save(source: string, state: TriggerCheckpoint): void {
    this.db
      .prepare('INSERT OR REPLACE INTO plugin_trigger_cursors VALUES (?,?)')
      .run(source, JSON.stringify(state))
  }

  lastAt(source: string): number | null {
    const at = this.db
      .prepare('SELECT MAX(at) AS at FROM plugin_trigger_batches WHERE source=?')
      .get(source)?.at
    return typeof at === 'number' ? at : null
  }

  history(): TriggerHistory[] {
    return this.db
      .prepare(
        'SELECT id,source,convKey,count,at,status,detail FROM plugin_trigger_batches ORDER BY id DESC LIMIT 60'
      )
      .all()
      .map((row) => ({
        id: Number(row.id),
        source: String(row.source),
        convKey: String(row.convKey),
        count: Number(row.count),
        at: Number(row.at),
        status: String(row.status),
        detail: row.detail === null ? null : String(row.detail)
      }))
  }

  private prune(now: number): void {
    this.db.prepare('DELETE FROM plugin_trigger_seen WHERE seen_at<=?').run(now - retention)
    this.db
      .prepare(
        `DELETE FROM plugin_trigger_batches WHERE due IS NULL AND id <= (SELECT id FROM plugin_trigger_batches ORDER BY id DESC LIMIT 1 OFFSET 499)`
      )
      .run()
  }

  record(
    source: string,
    convKey: string,
    now: number,
    status: string,
    detail: string | null = null
  ): void {
    this.prune(now)
    this.db
      .prepare(
        'INSERT INTO plugin_trigger_batches(source,convKey,count,at,status,detail) VALUES (?,?,1,?,?,?)'
      )
      .run(source, convKey, now, status, detail)
  }

  enqueue(event: PluginTriggerEvent, policy: BatchPolicy, now: number): number | null {
    const { source, convKey, dedupeKey } = event
    const lane = JSON.stringify([source, convKey, policy, event.trusted])
    this.db.exec('BEGIN IMMEDIATE')
    try {
      this.prune(now)
      const seen = this.db
        .prepare('INSERT OR IGNORE INTO plugin_trigger_seen VALUES (?,?,?)')
        .run(JSON.stringify([source, dedupeKey]), source, now)
      if (!seen.changes) {
        this.db.exec('COMMIT')
        return null
      }
      const row = policy.debounceMs
        ? this.db
            .prepare(
              `SELECT id,at,data FROM plugin_trigger_batches WHERE lane=? AND status='pending' AND due>? AND count<100 ORDER BY id DESC LIMIT 1`
            )
            .get(lane, now)
        : undefined
      const batch: TriggerBatch = row
        ? JSON.parse(String(row.data))
        : { uid: randomUUID(), events: [], policy }
      batch.events.push(event)
      const due = Math.min(
        now + (policy.debounceMs ?? 0),
        Number(row?.at ?? now) + (policy.maxWaitMs ?? 300000)
      )
      const data = JSON.stringify(batch)
      let id: number
      if (row) {
        id = Number(row.id)
        this.db
          .prepare('UPDATE plugin_trigger_batches SET count=count+1,due=?,data=? WHERE id=?')
          .run(due, data, id)
      } else {
        id = Number(
          this.db
            .prepare(
              `INSERT INTO plugin_trigger_batches(source,convKey,count,at,status,lane,due,data) VALUES (?,?,1,?,'pending',?,?,?)`
            )
            .run(source, convKey, now, lane, due, data).lastInsertRowid
        )
      }
      this.db.exec('COMMIT')
      return id
    } catch (error) {
      this.db.exec('ROLLBACK')
      throw error
    }
  }

  nextDue(): number | null {
    const next = this.db
      .prepare(
        `SELECT MIN(due) AS due FROM plugin_trigger_batches WHERE status IN ('pending','sending')`
      )
      .get()?.due
    return typeof next === 'number' ? next : null
  }

  claim(now: number, id?: number): { id: number; batch: TriggerBatch } | null {
    const row = this.db
      .prepare(
        `UPDATE plugin_trigger_batches SET status='sending',due=? WHERE id=(SELECT id FROM plugin_trigger_batches WHERE status IN ('pending','sending') AND due<=? AND (? IS NULL OR id=?) ORDER BY due,id LIMIT 1) RETURNING id,data`
      )
      .get(now + 60000, now, id ?? null, id ?? null)
    return row ? { id: Number(row.id), batch: JSON.parse(String(row.data)) } : null
  }

  finish(id: number, status: string, detail?: string): void {
    this.db
      .prepare(
        'UPDATE plugin_trigger_batches SET status=?,detail=?,data=NULL,due=NULL,lane=NULL WHERE id=?'
      )
      .run(status, detail ?? null, id)
  }

  cancel(source: string): void {
    this.db
      .prepare(
        `UPDATE plugin_trigger_batches SET status='cancelled',data=NULL,due=NULL,lane=NULL WHERE source=? AND status='pending'`
      )
      .run(source)
  }
}
