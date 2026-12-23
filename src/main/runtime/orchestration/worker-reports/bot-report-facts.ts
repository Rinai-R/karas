import { createHash } from 'node:crypto'
import type Database from '../../../sqlite/sync-database'
import { TERMINAL_DIRECT } from '../db/bot-home/dispatches'
import { ORIGINAL_MAILBOX } from '../db/worker-reports/worker-report-schema'
import { STRUCTURED_WORKER_INCARNATION_PREFIX } from '../terminal-authority/structured-sessions/structured-worker-incarnation'

export type TerminalReportScope = {
  runId: string
  dispatchId: string
  botId: string
  creatorHandle: string
  creatorIncarnation: string
  generation: number
}

export type BotReportFacts = {
  eventId: string
  sessionId: string | null
  terminal: TerminalReportScope | null
  botId: string | null
  operationId: string | null
  retryId: string | null
  privateItem: boolean
  received: boolean
  version: number
  mail: { messageId: string; body: string; version: number } | null
  inbox: { operationId: string; acceptedAt: number | null } | null
}

// A parent worker's mailbox is independent of its Bot's mailbox.
const DIRECT = `o.creator_session_id IS NOT NULL AND o.creator_dispatch_id IS NULL
 AND d.creator_dispatch_id IS NULL AND d.creator_handle IS NULL AND d.creator_karas_session_id = o.creator_session_id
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
      .prepare(`SELECT 1 FROM worker_report_bots b JOIN dispatch_contexts d ON d.id=b.dispatch_id
 JOIN worker_report_origins o ON o.dispatch_id=d.id
 WHERE d.id=? AND o.creator_session_id=? AND b.bot_id=? AND ${DIRECT}`)
      .get(dispatchId, sessionId, botId) !== undefined
  )
}

const PRIVATE = `(d.starter_person IS NULL OR d.starter_person='owner') AND d.creator_turn_source IS NULL
 AND (d.acts_for IS NULL OR d.acts_for='[{"kind":"owner"}]')`

const FACTS = `SELECT r.event_id, r.received_at, r.version, r.escalated_at, r.kind, r.dispatch_id,
 r.run_id, r.task_id, o.creator_session_id, COALESCE(h.bot_id,b.bot_id) AS bot_id,
 h.creator_handle, h.creator_incarnation, h.generation, ${PRIVATE} AS private_item,
 m.id AS message_id, m.read AS message_read, m.from_handle, m.subject, m.body, m.payload,
 e.operation_id AS inbox_id, e.accepted_at AS inbox_accepted, e.digest AS inbox_digest,
 CASE WHEN m.read=1 THEN m.whole_offer_operation_id END AS operation_id,
 (SELECT next.id FROM dispatch_contexts next WHERE next.task_id=d.task_id AND next.run_id=d.run_id
   AND next.retry_of_dispatch_id=d.id AND next.creator_dispatch_id IS NULL
   AND ((next.creator_karas_session_id=o.creator_session_id AND next.creator_handle IS NULL)
     OR EXISTS (SELECT 1 FROM bot_home_dispatches retry WHERE retry.dispatch_id=next.id
       AND retry.bot_id=h.bot_id AND retry.run_id=h.run_id AND retry.creator_handle=next.creator_handle))
   AND next.starter_person IS d.starter_person AND next.acts_for IS d.acts_for
   AND next.rowid>d.rowid ORDER BY next.rowid LIMIT 1) AS retry_id
 FROM worker_report_receipts r JOIN dispatch_contexts d ON d.id=r.dispatch_id
 JOIN worker_report_origins o ON o.dispatch_id=d.id JOIN runs ON runs.id=r.run_id
 LEFT JOIN worker_report_bots b ON b.dispatch_id=d.id
 LEFT JOIN bot_home_dispatches h ON h.dispatch_id=d.id
 LEFT JOIN message_dispatch_provenance p ON p.message_id=r.message_id AND p.dispatch_id=d.id AND p.task_id=d.task_id
 LEFT JOIN messages m ON m.id=p.message_id AND m.run_id=r.run_id AND m.delivery_contract <> 'audit_only'
   AND m.to_handle=${ORIGINAL_MAILBOX} AND m.type IN ('worker_done','escalation')
   AND CASE WHEN json_valid(m.payload) THEN
     COALESCE(json_extract(m.payload,'$.dispatchId'),d.id)=d.id AND
     COALESCE(json_extract(m.payload,'$.taskId'),d.task_id)=d.task_id AND
     COALESCE(json_extract(m.payload,'$.outcome'),r.kind)=r.kind
     ELSE 1 END
 LEFT JOIN bot_home_events e ON e.bot_id=COALESCE(h.bot_id,b.bot_id) AND e.source='worker'
   AND e.source_key=r.event_id AND e.message_id=m.id AND e.state<>'cancelled'
   AND e.version=r.version-(r.escalated_at IS NOT NULL)
 WHERE r.event_id IN (SELECT value FROM json_each(?)) AND r.handled_at IS NULL
 AND r.attempt_id=d.id AND r.run_id=d.run_id AND r.task_id=d.task_id
 AND ((h.dispatch_id IS NULL AND ${DIRECT}) OR (b.dispatch_id IS NULL AND ${TERMINAL_DIRECT}))
 AND (r.kind='unknown' OR (o.stop_requested_at IS NULL AND NOT EXISTS (
 SELECT 1 FROM worker_dispatches w WHERE w.dispatch_id=d.id AND w.state IN ('stopping','stop_unknown','stopped'))))
 AND ((r.kind='failed' AND d.status IN ('failed','circuit_broken'))
   OR (r.kind='succeeded' AND d.status='completed')
   OR (r.kind IN ('blocked','unknown') AND d.status IN ('pending','dispatched')))`

export function botReportFacts(db: Database.Database, ids: string[]): BotReportFacts[] {
  if (!ids.length) {
    return []
  }
  return db
    .prepare(FACTS)
    .all(JSON.stringify(ids))
    .map((row) => {
      const eventId = String(row.event_id)
      const sessionId = typeof row.creator_session_id === 'string' ? row.creator_session_id : null
      const botId = typeof row.bot_id === 'string' ? row.bot_id : null
      const terminal =
        !sessionId && botId
          ? {
              botId,
              runId: String(row.run_id),
              dispatchId: String(row.dispatch_id),
              creatorHandle: String(row.creator_handle),
              creatorIncarnation: String(row.creator_incarnation),
              generation: Number(row.generation)
            }
          : null
      const version = Number(row.version)
      const received = row.received_at !== null
      const privateItem = row.private_item === 1
      // Whoever read the message already has it. An accepted offer still settles its own receipt.
      const open = row.message_read === 0 || typeof row.inbox_accepted === 'number'
      const mail =
        !received && privateItem && open && typeof row.message_id === 'string'
          ? {
              messageId: row.message_id,
              // Escalation advances the receipt CAS but does not change an outstanding offer.
              version: version - Number(row.escalated_at !== null),
              body: JSON.stringify({
                eventId,
                dispatchId: row.dispatch_id,
                runId: row.run_id,
                taskId: row.task_id,
                kind: row.kind,
                messageId: row.message_id,
                from: row.from_handle,
                subject: row.subject,
                body: row.body,
                payload: row.payload,
                origin: createHash('sha256')
                  .update(JSON.stringify(terminal ?? sessionId))
                  .digest('hex')
              })
            }
          : null
      return {
        eventId,
        sessionId,
        terminal,
        botId,
        version,
        received,
        privateItem,
        mail,
        inbox:
          mail &&
          typeof row.inbox_id === 'string' &&
          row.inbox_digest === createHash('sha256').update(mail.body).digest('hex')
            ? {
                operationId: row.inbox_id,
                acceptedAt: typeof row.inbox_accepted === 'number' ? row.inbox_accepted : null
              }
            : null,
        operationId: typeof row.operation_id === 'string' ? row.operation_id : null,
        retryId: typeof row.retry_id === 'string' ? row.retry_id : null
      }
    })
}
