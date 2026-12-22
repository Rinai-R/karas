import type Database from '../../../sqlite/sync-database'
import { ORIGINAL_MAILBOX } from '../db/worker-reports/worker-report-schema'
import { STRUCTURED_WORKER_INCARNATION_PREFIX } from '../terminal-authority/structured-sessions/structured-worker-incarnation'

export type BotReportFacts = {
  eventId: string
  sessionId: string
  botId: string | null
  operationId: string | null
  retryId: string | null
  privateItem: boolean
  received: boolean
}

// Session creators alone can attest Bot consumption. A parent worker's mailbox is independent.
const DIRECT = `o.creator_session_id IS NOT NULL AND o.creator_dispatch_id IS NULL
 AND d.creator_handle IS NULL AND d.creator_karas_session_id = o.creator_session_id
 AND NOT EXISTS (SELECT 1 FROM worker_terminal_resources t
 WHERE t.process_incarnation = '${STRUCTURED_WORKER_INCARNATION_PREFIX}' || o.creator_session_id)`

export function bindReportBot(
  db: Database.Database,
  dispatchId: string,
  sessionId: string,
  botId: string
) {
  return (
    db
      .prepare(`INSERT INTO worker_report_bots(dispatch_id,bot_id)
 SELECT d.id,? FROM dispatch_contexts d JOIN worker_report_origins o ON o.dispatch_id=d.id
 WHERE d.id=? AND o.creator_session_id=? AND ${DIRECT}
 ON CONFLICT(dispatch_id) DO NOTHING`)
      .run(botId, dispatchId, sessionId).changes > 0 ||
    db
      .prepare('SELECT 1 FROM worker_report_bots WHERE dispatch_id=? AND bot_id=?')
      .get(dispatchId, botId) !== undefined
  )
}

export function botReportFacts(db: Database.Database, ids: string[]): BotReportFacts[] {
  if (!ids.length) {
    return []
  }
  const rows = db
    .prepare(`SELECT r.event_id, r.received_at, o.creator_session_id, b.bot_id,
 d.acts_for IS NULL AND (d.starter_person IS NULL OR d.starter_person='owner') AS private_item,
 CASE WHEN m.read=1 AND m.delivery_contract <> 'audit_only' AND m.to_handle=${ORIGINAL_MAILBOX}
 THEN m.whole_offer_operation_id END AS operation_id,
 (SELECT next.id FROM dispatch_contexts next WHERE next.task_id=d.task_id AND next.run_id=d.run_id
   AND next.retry_of_dispatch_id=d.id AND next.creator_karas_session_id=o.creator_session_id
   AND next.creator_dispatch_id IS NULL AND next.creator_handle IS NULL
   AND next.starter_person IS d.starter_person AND next.acts_for IS d.acts_for
   AND next.rowid>d.rowid ORDER BY next.rowid LIMIT 1) AS retry_id
 FROM worker_report_receipts r JOIN dispatch_contexts d ON d.id=r.dispatch_id
 JOIN worker_report_origins o ON o.dispatch_id=d.id JOIN runs ON runs.id=r.run_id
 LEFT JOIN worker_report_bots b ON b.dispatch_id=d.id
 LEFT JOIN messages m ON m.id=r.message_id AND m.run_id=r.run_id
 WHERE r.event_id IN (SELECT value FROM json_each(?)) AND r.handled_at IS NULL
 AND r.kind IN ('failed','blocked','unknown') AND ${DIRECT}
 AND (r.kind='unknown' OR (o.stop_requested_at IS NULL AND NOT EXISTS (
 SELECT 1 FROM worker_dispatches w WHERE w.dispatch_id=d.id AND w.state IN ('stopping','stop_unknown','stopped'))))
 AND (r.kind='failed' AND d.status IN ('failed','circuit_broken') OR r.kind<>'failed' AND d.status IN ('pending','dispatched'))`)
    .all(JSON.stringify(ids))
  return rows.map((row) => ({
    eventId: String(row.event_id),
    received: row.received_at !== null,
    sessionId: String(row.creator_session_id),
    botId: typeof row.bot_id === 'string' ? row.bot_id : null,
    operationId: typeof row.operation_id === 'string' ? row.operation_id : null,
    retryId: typeof row.retry_id === 'string' ? row.retry_id : null,
    privateItem: row.private_item === 1
  }))
}
