// Bundled into both host entry points. Only this worker opens the profile journal.
export const triggerJournalWorkerSource = `
const { parentPort, workerData } = require('node:worker_threads')
const { DatabaseSync } = require('node:sqlite')
const { randomUUID } = require('node:crypto')
const retention = 7 * 86400000

class TriggerJournal {
  constructor(db) {
    this.db = db
    db.exec(\`
      PRAGMA busy_timeout = 3000;
      CREATE TABLE IF NOT EXISTS plugin_trigger_seen (
        dedupe_key TEXT PRIMARY KEY, source TEXT NOT NULL, seen_at INTEGER NOT NULL
);
      CREATE INDEX IF NOT EXISTS trigger_expiry ON plugin_trigger_seen(seen_at);
      CREATE INDEX IF NOT EXISTS trigger_seen_source ON plugin_trigger_seen(source);
      CREATE TABLE IF NOT EXISTS plugin_trigger_cursors (source TEXT PRIMARY KEY, state TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS plugin_trigger_batches (
        id INTEGER PRIMARY KEY, source TEXT NOT NULL, convKey TEXT NOT NULL,
        count INTEGER NOT NULL, at INTEGER NOT NULL, status TEXT NOT NULL, detail TEXT,
        lane TEXT, due INTEGER, data TEXT
);
      CREATE INDEX IF NOT EXISTS trigger_due ON plugin_trigger_batches(status,due);
      CREATE INDEX IF NOT EXISTS trigger_lane ON plugin_trigger_batches(lane);
      CREATE INDEX IF NOT EXISTS trigger_recent ON plugin_trigger_batches(source,at)
    \`)
  }

  checkpoints() {
    return new Map(
      this.db
        .prepare('SELECT source,state FROM plugin_trigger_cursors')
        .all()
        .map((row) => [row.source, JSON.parse(row.state)])
    )
  }

  cancelAndSave(source, state) {
    this.transaction(() => {
      this.db
        .prepare(
          \`UPDATE plugin_trigger_batches SET status='cancelled',data=NULL,due=NULL,lane=NULL WHERE source=? AND status IN ('pending','sending')\`
        )
        .run(source)
      this.save(source, state)
    })
  }

  delete(source) {
    this.transaction(() => {
      this.db.prepare('DELETE FROM plugin_trigger_cursors WHERE source=?').run(source)
      this.db.prepare('DELETE FROM plugin_trigger_seen WHERE source=?').run(source)
      this.db.prepare('DELETE FROM plugin_trigger_batches WHERE source=?').run(source)
    })
  }

  transaction(change) {
    this.db.exec('BEGIN IMMEDIATE')
    try {
      change()
      this.db.exec('COMMIT')
    } catch (error) {
      this.db.exec('ROLLBACK')
      throw error
    }
  }

  save(source, state) {
    this.db
      .prepare('INSERT OR REPLACE INTO plugin_trigger_cursors VALUES (?,?)')
      .run(source, JSON.stringify(state))
  }

  activity() {
    const times = this.db
      .prepare('SELECT source,MAX(at) AS at FROM plugin_trigger_batches GROUP BY source')
      .all()
    return { last: new Map(times.map((row) => [row.source, row.at])), history: this.history() }
  }

  history() {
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

  prune(now) {
    this.db.prepare('DELETE FROM plugin_trigger_seen WHERE seen_at<=?').run(now - retention)
    this.db
      .prepare(
        \`DELETE FROM plugin_trigger_batches WHERE due IS NULL AND id <= (SELECT id FROM plugin_trigger_batches ORDER BY id DESC LIMIT 1 OFFSET 499)\`
      )
      .run()
  }

  record(source, convKey, now, status, detail = null) {
    this.prune(now)
    this.db
      .prepare(
        'INSERT INTO plugin_trigger_batches(source,convKey,count,at,status,detail) VALUES (?,?,1,?,?,?)'
      )
      .run(source, convKey, now, status, detail)
  }

  enqueue(event, policy, now) {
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
              \`SELECT id,at,data FROM plugin_trigger_batches WHERE lane=? AND status='pending' AND due>? AND count<100 ORDER BY id DESC LIMIT 1\`
            )
            .get(lane, now)
        : undefined
      const batch = row ? JSON.parse(String(row.data)) : { uid: randomUUID(), events: [], policy }
      batch.events.push(event)
      const due = Math.min(
        now + (policy.debounceMs ?? 0),
        Number(row?.at ?? now) + (policy.maxWaitMs ?? 300000)
      )
      const data = JSON.stringify(batch)
      let id
      if (row) {
        id = Number(row.id)
        this.db
          .prepare('UPDATE plugin_trigger_batches SET count=count+1,due=?,data=? WHERE id=?')
          .run(due, data, id)
      } else {
        id = Number(
          this.db
            .prepare(
              \`INSERT INTO plugin_trigger_batches(source,convKey,count,at,status,lane,due,data) VALUES (?,?,1,?,'pending',?,?,?)\`
            )
            .run(source, convKey, now, lane, due, data).lastInsertRowid
        )
      }
      this.db.exec('COMMIT')
      return { id, due }
    } catch (error) {
      this.db.exec('ROLLBACK')
      throw error
    }
  }

  nextDue() {
    const next = this.db
      .prepare(
        \`SELECT MIN(due) AS due FROM plugin_trigger_batches WHERE status IN ('pending','sending')\`
      )
      .get()?.due
    return typeof next === 'number' ? next : null
  }

  claim(now, id) {
    const row = this.db
      .prepare(
        \`UPDATE plugin_trigger_batches SET status='sending',due=? WHERE id=(SELECT id FROM plugin_trigger_batches WHERE status IN ('pending','sending') AND due<=? AND (? IS NULL OR id=?) ORDER BY due,id LIMIT 1) RETURNING id,data\`
      )
      .get(now + 60000, now, id ?? null, id ?? null)
    return row ? { id: Number(row.id), batch: JSON.parse(String(row.data)) } : null
  }

  finish(id, uid, status, detail) {
    // Deleting the latest instance can free a row ID while dispatch is still finishing.
    this.db
      .prepare(
        \`UPDATE plugin_trigger_batches SET status=?,detail=?,data=NULL,due=NULL,lane=NULL WHERE id=? AND status='sending' AND json_extract(data,'$.uid')=?\`
      )
      .run(status, detail ?? null, id, uid)
  }
}

const journal = new TriggerJournal(new DatabaseSync(workerData.path))
parentPort.on('message', ({ id, op, args }) => {
  try {
    parentPort.postMessage({ id, value: journal[op](...args) })
  } catch (error) {
    parentPort.postMessage({ id, error: error.message })
  }
})
`
