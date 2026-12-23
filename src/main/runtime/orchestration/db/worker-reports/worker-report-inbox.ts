import { createHash } from 'node:crypto'
import type Database from '../../../../sqlite/sync-database'
import { botReportFacts } from '../../worker-reports/bot-report-facts'
import type { WorkerReportReceipt } from './worker-report-store'

type WorkerEvent = {
  botId: string
  sourceKey: string
  messageId: string
  body: string
  version?: number
}

/** The same source check gates enqueue, claim, read, ack and receipt reconciliation. */
export function isCurrentWorkerEvent(db: Database.Database, event: WorkerEvent): boolean {
  const [fact] = botReportFacts(db, [event.sourceKey])
  return Boolean(
    fact?.mail &&
    fact.botId === event.botId &&
    fact.mail.messageId === event.messageId &&
    fact.mail.version === event.version &&
    fact.mail.body === event.body
  )
}

/** The inbox can commit before the mailbox. Reconcile both mailbox and receipt in one transaction. */
export function consumeWorkerHomeMail(
  db: Database.Database,
  row: WorkerReportReceipt,
  botId: string,
  operationId: string,
  acceptedAt: number
) {
  const event = db
    .prepare(`SELECT body, version, digest FROM bot_home_events
    WHERE bot_id=? AND source='worker' AND source_key=? AND message_id=? AND operation_id=?
      AND state='settled' AND accepted_at=? AND attempt>0`)
    .get(botId, row.eventId, row.messageId, operationId, acceptedAt)
  if (
    !row.messageId ||
    !event ||
    typeof event.body !== 'string' ||
    event.digest !== createHash('sha256').update(event.body).digest('hex') ||
    !isCurrentWorkerEvent(db, {
      botId,
      sourceKey: row.eventId,
      messageId: row.messageId,
      version: Number(event.version),
      body: event.body
    })
  ) {
    throw new Error('Missing worker report consumption evidence')
  }
  db.prepare(`UPDATE messages SET read=1, whole_offer_operation_id=?,
    delivered_at=COALESCE(delivered_at,datetime('now')), pointer_enter_pending=0,
    pointer_pty_id=NULL, pointer_process_incarnation=NULL WHERE id=? AND run_id=?`).run(
    operationId,
    row.messageId,
    row.runId
  )
}
