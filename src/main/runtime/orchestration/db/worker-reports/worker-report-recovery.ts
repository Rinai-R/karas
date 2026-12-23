import type Database from '../../../../sqlite/sync-database'
import {
  blockedReports,
  clearUnknown,
  linkTerminalMail,
  ORIGINAL_MAILBOX,
  retireReports,
  terminalReports,
  unknownReport
} from './worker-report-schema'
import type { WorkerReportPage, WorkerReportRecovery } from './worker-report-store'

// Reconcile older writers a page at a time. Active attempts have a separate cursor so that
// scanning a large settled history cannot delay stale observations.
function replayReports(db: Database.Database, cursor: string, limit: number): string {
  const page = db
    .prepare('SELECT id FROM dispatch_contexts WHERE id > ? ORDER BY id LIMIT ?')
    .all(cursor, limit)
  if (!page.length) {
    return ''
  }
  const end = String(page.at(-1)?.id)
  const range = 'd.id > ? AND d.id <= ?'
  for (const sql of retireReports(range)) {
    db.prepare(sql).run(cursor, end)
  }
  // Dispatches already settled when tracking was installed are history, not pending work.
  db.prepare(
    terminalReports(`${range} AND (o.dispatch_id IS NOT NULL OR
    unixepoch(d.completed_at, 'subsec') * 1000 >= (SELECT installed_at FROM worker_report_scan))`)
  ).run(cursor, end)
  db.prepare(blockedReports(range)).run(cursor, end)
  db.prepare(linkTerminalMail('dispatch_id > ? AND dispatch_id <= ?')).run(cursor, end)
  db.prepare(
    clearUnknown(
      `dispatch_id IN (SELECT id FROM dispatch_contexts d WHERE ${range}
        AND d.status IN ('completed','failed','circuit_broken'))`,
      '?'
    )
  ).run(Date.now(), cursor, end)
  return page.length === limit ? end : ''
}

const ACTIVE = `SELECT d.id, w.state, p.presence,
  CAST(unixepoch(w.updated_at, 'subsec') * 1000 AS INTEGER) AS state_at,
  CASE WHEN json_valid(turn.payload) THEN json_extract(turn.payload, '$.turn') END AS turn,
  CASE WHEN json_valid(live.payload) THEN json_extract(live.payload, '$.status') END AS liveness,
  CAST(MAX(
    COALESCE(unixepoch(d.dispatched_at, 'subsec'), unixepoch(d.created_at, 'subsec'), 0) * 1000,
    COALESCE(unixepoch(d.last_heartbeat_at, 'subsec'), 0) * 1000,
    COALESCE(unixepoch(d.progress_updated_at, 'subsec'), 0) * 1000,
    COALESCE(unixepoch(p.updated_at, 'subsec'), 0) * 1000,
    COALESCE(turn.home_received_at, 0), COALESCE(live.home_received_at, 0),
    COALESCE((SELECT MAX(observed_at) FROM worker_report_receipts r
      WHERE r.dispatch_id = d.id AND r.kind = 'blocked'), 0)
  ) AS INTEGER) AS evidence
FROM dispatch_contexts d
LEFT JOIN worker_dispatches w ON w.dispatch_id = d.id
LEFT JOIN worker_presence p ON p.dispatch_id = d.id
LEFT JOIN attempt_observation_facts turn ON turn.id = (
  SELECT id FROM attempt_observation_facts WHERE dispatch_id = d.id AND facet = 'process_turn'
  ORDER BY sequence DESC LIMIT 1)
LEFT JOIN attempt_observation_facts live ON live.id = (
  SELECT id FROM attempt_observation_facts WHERE dispatch_id = d.id AND facet = 'liveness'
  ORDER BY sequence DESC LIMIT 1)
WHERE d.status IN ('pending','dispatched') AND d.id > ? ORDER BY d.id LIMIT ?`

function reconcileEvidence(
  db: Database.Database,
  cursor: string,
  limit: number,
  now: number,
  staleAfterMs: number
): string {
  const page = db.prepare(ACTIVE).all(cursor, limit)
  const unknown = db.prepare(unknownReport('d.id = ?', '?', '?', '?'))
  const stop = db.prepare(
    `INSERT INTO worker_report_origins(dispatch_id, stop_requested_at) VALUES (?, ?)
     ON CONFLICT(dispatch_id) DO UPDATE SET stop_requested_at = excluded.stop_requested_at
       WHERE stop_requested_at IS NULL`
  )
  const restored = db.prepare(clearUnknown("dispatch_id = ? AND reason = 'stale'", '?'))
  for (const row of page) {
    const evidence = Number(row.evidence)
    if (row.state === 'stopping' || row.state === 'stop_unknown') {
      stop.run(row.id, row.state_at)
    }
    if (row.state === 'stop_unknown' || row.state === 'start_unknown') {
      unknown.run(row.state, row.state_at, row.state_at, row.state_at, row.id, row.state_at)
    } else if (
      row.presence === 'prompt' ||
      row.presence === 'resting' ||
      row.turn === 'waiting' ||
      row.liveness === 'exited' ||
      now - evidence < staleAfterMs
    ) {
      restored.run(now, row.id)
    } else {
      unknown.run('stale', now, now, evidence, row.id, evidence)
    }
  }
  return page.length === limit ? String(page.at(-1)?.id) : ''
}

function repairAndWake(db: Database.Database, page: WorkerReportPage): string[] {
  const missing = db.prepare(
    `SELECT ${ORIGINAL_MAILBOX} AS mailbox FROM worker_report_origins o JOIN runs ON runs.id = ?
     WHERE o.dispatch_id = ? AND (?='failed'
       OR EXISTS (SELECT 1 FROM bot_home_dispatches WHERE dispatch_id=o.dispatch_id)
       OR EXISTS (SELECT 1 FROM worker_report_bots WHERE dispatch_id=o.dispatch_id))
       AND NOT EXISTS (SELECT 1 FROM worker_presence WHERE dispatch_id = o.dispatch_id AND report IS NOT NULL)`
  )
  const wake = db.prepare(
    `SELECT m.to_handle FROM messages m JOIN runs ON runs.id = m.run_id
     JOIN worker_report_origins o ON o.dispatch_id = ?
     WHERE m.id = ? AND m.read = 0 AND m.delivered_at IS NULL AND m.delivery_contract <> 'audit_only'
       AND NOT EXISTS (SELECT 1 FROM bot_home_dispatches WHERE dispatch_id=o.dispatch_id)
       AND m.to_handle = ${ORIGINAL_MAILBOX}`
  )
  const mailboxes = new Set<string>()
  for (const item of page.items) {
    if (item.receivedAt !== null) {
      continue
    }
    const { dispatchId, runId, taskId, eventId } = item
    if (
      (item.kind === 'failed' || item.kind === 'succeeded') &&
      !item.messageId &&
      item.stopRequestedAt === null
    ) {
      const mailbox = missing.get(runId, dispatchId, item.kind)?.mailbox
      if (typeof mailbox !== 'string') {
        continue
      }
      const id = `msg_${eventId}`
      db.prepare(
        'INSERT INTO message_dispatch_provenance(message_id, dispatch_id, task_id) VALUES (?, ?, ?)'
      ).run(id, dispatchId, taskId)
      db.prepare(
        `INSERT INTO messages(id, run_id, from_handle, to_handle, type, priority, subject, payload)
         VALUES (?, ?, ?, ?, ?, 'high', ?, json_object('dispatchId', ?, 'taskId', ?, 'outcome', ?))`
      ).run(
        id,
        runId,
        `dispatch:${dispatchId}`,
        mailbox,
        item.kind === 'failed' ? 'escalation' : 'worker_done',
        item.kind === 'failed' ? 'Worker failed' : 'Worker completed',
        dispatchId,
        taskId,
        item.kind
      )
      db.prepare('UPDATE worker_report_receipts SET message_id = ? WHERE event_id = ?').run(
        id,
        eventId
      )
      item.messageId = id
    }
    if (item.messageId) {
      const mailbox = wake.get(dispatchId, item.messageId)?.to_handle
      if (typeof mailbox === 'string') {
        mailboxes.add(mailbox)
      }
    }
  }
  return [...mailboxes]
}

export function recoverWorkerReports(
  db: Database.Database,
  { now = Date.now(), staleAfterMs = 15 * 60_000 }: { now?: number; staleAfterMs?: number },
  limit: number,
  pending: (cursor: string) => WorkerReportPage
): WorkerReportRecovery {
  const scan = db
    .prepare('SELECT history, active, pending FROM worker_report_scan WHERE id = 1')
    .get()
  const history = replayReports(db, String(scan?.history ?? ''), limit)
  const active = reconcileEvidence(db, String(scan?.active ?? ''), limit, now, staleAfterMs)
  const page = pending(String(scan?.pending ?? ''))
  const mailboxes = repairAndWake(db, page)
  db.prepare(
    `INSERT INTO worker_report_scan(id, history, active, pending) VALUES (1, ?, ?, ?)
     ON CONFLICT(id) DO UPDATE SET history = excluded.history, active = excluded.active,
       pending = excluded.pending WHERE history <> excluded.history OR active <> excluded.active
       OR pending <> excluded.pending`
  ).run(history, active, page.nextCursor ?? '')
  return {
    mailboxes,
    overdue: page.items.filter((item) => item.dueAt <= now && item.escalatedAt === null)
  }
}
