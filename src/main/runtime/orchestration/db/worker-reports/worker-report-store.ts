import type Database from '../../../../sqlite/sync-database'
import { runLifecycleWriteTransaction } from '../lifecycle-write-transaction-runner'
import { recoverWorkerReports } from './worker-report-recovery'
import { HANDLE_MS, ORIGINAL_MAILBOX } from './worker-report-schema'
import { TERMINAL_DIRECT } from '../bot-home/dispatches'
import type { TerminalReportScope } from '../../worker-reports/bot-report-facts'
import { consumeWorkerHomeMail } from './worker-report-inbox'

export type WorkerReportScope =
  | TerminalReportScope
  | { runId: string; creatorSessionId: string }
  | { host: true; botsOnly?: boolean }
export type WorkerReportReceipt = {
  eventId: string
  dispatchId: string
  attemptId: string
  runId: string
  taskId: string
  originRef: string | null
  kind: 'succeeded' | 'failed' | 'cancelled' | 'blocked' | 'unknown'
  reason: string
  episode: number
  sourceRef: string
  messageId: string | null
  observedAt: number
  lastEvidenceAt: number | null
  stopRequestedAt: number | null
  dueAt: number
  receivedAt: number | null
  handledAt: number | null
  dispositionRef: string | null
  escalatedAt: number | null
  version: number
}
export type WorkerReportPage = { items: WorkerReportReceipt[]; nextCursor: string | null }
export type WorkerReportRecovery = { mailboxes: string[]; overdue: WorkerReportReceipt[] }

type Change = { eventId: string; version: number }
type Mutation = Change &
  (
    | {
        kind: 'receive'
        scope: WorkerReportScope
        operationId: string
        sessionId?: string
        homeBotId?: string
        acceptedAt?: number
      }
    | { kind: 'resolve'; scope: WorkerReportScope; actionRef: string; ownerDecision?: boolean }
    | { kind: 'escalate' }
  )

/** Private Host commands. The Host verifies journal consumption, persisted Router actions and
 * private notice delivery before submitting the respective mutations. Never forward RPC input. */
export type WorkerReportCommand =
  | { kind: 'pending'; scope: WorkerReportScope; cursor?: string; limit?: number }
  | { kind: 'recover'; now?: number; staleAfterMs?: number; limit?: number }
  | Mutation

const COLUMNS = `r.event_id AS eventId, r.dispatch_id AS dispatchId, r.attempt_id AS attemptId,
  r.run_id AS runId, r.task_id AS taskId, r.origin_ref AS originRef, r.kind, r.reason, r.episode,
  r.source_ref AS sourceRef, r.message_id AS messageId, r.observed_at AS observedAt,
  r.last_evidence_at AS lastEvidenceAt, r.stop_requested_at AS stopRequestedAt, r.due_at AS dueAt,
  r.received_at AS receivedAt, r.handled_at AS handledAt, r.disposition_ref AS dispositionRef,
  r.escalated_at AS escalatedAt, r.version`

function visibility(scope: WorkerReportScope) {
  if ('host' in scope) {
    if (scope.host !== true) {
      throw new Error('Invalid report scope')
    }
    return {
      where: scope.botsOnly
        ? `(r.kind IN ('failed','blocked','unknown') OR (r.kind='succeeded' AND r.received_at IS NULL))
           AND EXISTS (SELECT 1 FROM worker_report_origins origin WHERE origin.dispatch_id=r.dispatch_id
             AND origin.creator_dispatch_id IS NULL AND (origin.creator_session_id IS NOT NULL
               OR EXISTS (SELECT 1 FROM bot_home_dispatches h WHERE h.dispatch_id=r.dispatch_id)))`
        : '1',
      args: []
    }
  }
  if ('creatorIncarnation' in scope) {
    return {
      where: `r.run_id=? AND r.dispatch_id=? AND EXISTS (
        SELECT 1 FROM dispatch_contexts d JOIN worker_report_origins o ON o.dispatch_id=d.id
        JOIN runs ON runs.id=r.run_id JOIN bot_home_dispatches h ON h.dispatch_id=d.id
        WHERE d.id=r.dispatch_id AND h.bot_id=? AND h.creator_handle=?
          AND h.creator_incarnation=? AND h.generation=? AND ${TERMINAL_DIRECT})`,
      args: [
        scope.runId,
        scope.dispatchId,
        scope.botId,
        scope.creatorHandle,
        scope.creatorIncarnation,
        scope.generation
      ]
    }
  }
  if (!scope.runId || !scope.creatorSessionId) {
    throw new Error('Invalid report scope')
  }
  return {
    where: `r.run_id = ? AND EXISTS (SELECT 1 FROM worker_report_origins o
              WHERE o.dispatch_id = r.dispatch_id AND o.creator_session_id = ?)`,
    args: [scope.runId, scope.creatorSessionId]
  }
}

function pending(db: Database.Database, scope: WorkerReportScope, cursor: string, limit: number) {
  const { where, args } = visibility(scope)
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: COLUMNS projects the schema-checked receipt fields.
  const items = db
    .prepare(
      `SELECT ${COLUMNS} FROM worker_report_receipts r
       WHERE r.handled_at IS NULL AND r.event_id > ? AND ${where}
       AND (r.kind <> 'blocked' OR EXISTS (
         SELECT 1 FROM dispatch_contexts d LEFT JOIN worker_dispatches w ON w.dispatch_id=d.id
         LEFT JOIN worker_report_origins o ON o.dispatch_id=d.id
         WHERE d.id=r.dispatch_id AND d.status IN ('pending','dispatched') AND o.stop_requested_at IS NULL
           AND (w.state IS NULL OR w.state NOT IN ('stopping','stop_unknown','stopped'))))
       AND (r.kind <> 'failed' OR NOT EXISTS (SELECT 1 FROM dispatch_contexts d
         WHERE d.id=r.dispatch_id AND d.status='completed')) ORDER BY r.event_id LIMIT ?`
    )
    .all(cursor, ...args, limit + 1) as WorkerReportReceipt[]
  const more = items.length > limit
  if (more) {
    items.pop()
  }
  return { items, nextCursor: more ? items[limit - 1].eventId : null }
}

function changeReceipt(db: Database.Database, command: Mutation): WorkerReportReceipt {
  const { eventId, version } = command
  const { where, args } = visibility(command.kind === 'escalate' ? { host: true } : command.scope)
  const read = () => {
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: same projection as pending, by primary key.
    const row = db
      .prepare(`SELECT ${COLUMNS} FROM worker_report_receipts r WHERE r.event_id = ? AND ${where}`)
      .get(eventId, ...args) as WorkerReportReceipt | undefined
    if (!row) {
      throw new Error('Worker report not found')
    }
    return row
  }
  const row = read()
  const now = Date.now()
  let set: string
  let values: (number | string)[]
  switch (command.kind) {
    case 'receive': {
      const { operationId, sessionId, homeBotId, scope } = command
      if (
        !operationId.trim() ||
        'host' in scope ||
        ('creatorSessionId' in scope
          ? scope.creatorSessionId !== sessionId
          : scope.botId !== homeBotId || sessionId !== undefined)
      ) {
        throw new Error('Invalid worker report recipient')
      }
      if (row.receivedAt !== null) {
        if (
          db
            .prepare('SELECT 1 FROM worker_report_receipts WHERE event_id=? AND operation_id=?')
            .get(eventId, operationId)
        ) {
          return row
        }
        throw new Error('Worker report already received')
      }
      if (row.handledAt !== null || row.version !== version) {
        throw new Error('Worker report version conflict')
      }
      const acceptedAt = command.acceptedAt ?? now
      if (!Number.isSafeInteger(acceptedAt) || acceptedAt < row.observedAt || acceptedAt > now) {
        throw new Error('Invalid report acceptance time')
      }
      if (homeBotId) {
        if (command.acceptedAt === undefined) {
          throw new Error('Missing worker report acceptance time')
        }
        consumeWorkerHomeMail(db, row, homeBotId, operationId, acceptedAt)
      } else {
        // A reservation or terminal pointer cannot establish Chat consumption.
        const consumed = db
          .prepare(`SELECT 1 FROM messages m JOIN runs ON runs.id=m.run_id
          JOIN worker_report_origins o ON o.dispatch_id=?
          JOIN dispatch_contexts d ON d.id=o.dispatch_id AND d.run_id=m.run_id
          JOIN message_dispatch_provenance p ON p.message_id=m.id AND p.dispatch_id=d.id AND p.task_id=d.task_id
          WHERE m.id=? AND m.run_id=? AND m.read=1 AND m.to_handle=${ORIGINAL_MAILBOX}
            AND d.creator_karas_session_id=o.creator_session_id AND d.creator_dispatch_id IS o.creator_dispatch_id
            AND m.whole_offer_operation_id=? AND m.delivery_contract <> 'audit_only'`)
          .get(row.dispatchId, row.messageId, row.runId, operationId)
        if (!consumed) {
          throw new Error('Missing worker report consumption evidence')
        }
      }
      set = 'received_at = ?, operation_id = ?, due_at = ?, escalated_at = NULL'
      values = [acceptedAt, operationId, acceptedAt + HANDLE_MS]
      break
    }
    case 'resolve':
      if (!command.actionRef.trim() || (row.receivedAt === null && !command.ownerDecision)) {
        throw new Error('Missing worker report disposition evidence')
      }
      if (row.dispositionRef === command.actionRef) {
        return row
      }
      set = 'handled_at = ?, disposition_ref = ?'
      values = [now, command.actionRef]
      break
    case 'escalate':
      if (row.escalatedAt !== null) {
        return row
      }
      if (row.kind !== 'unknown' && row.dueAt > now) {
        throw new Error('Worker report is not overdue')
      }
      set = 'escalated_at = ?'
      values = [now]
      break
  }
  if (row.handledAt !== null || row.version !== version) {
    throw new Error('Worker report version conflict')
  }
  db.prepare(
    `UPDATE worker_report_receipts SET ${set}, version = version + 1 WHERE event_id = ?`
  ).run(...values, eventId)
  return read()
}

export function runWorkerReportCommand(
  db: Database.Database,
  command: WorkerReportCommand
): WorkerReportPage | WorkerReportReceipt | WorkerReportRecovery {
  if (command.kind === 'pending' || command.kind === 'recover') {
    const limit = Math.min(250, Math.max(1, Math.floor(command.limit ?? 100)))
    if (command.kind === 'pending') {
      return pending(db, command.scope, command.cursor ?? '', limit)
    }
    return runLifecycleWriteTransaction(db, 'worker_report_recover', () =>
      recoverWorkerReports(db, command, limit, (cursor) =>
        pending(db, { host: true }, cursor, limit)
      )
    )
  }
  return runLifecycleWriteTransaction(db, 'worker_report_change', () => changeReceipt(db, command))
}
