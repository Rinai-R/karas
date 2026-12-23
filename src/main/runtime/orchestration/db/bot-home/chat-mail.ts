import { createHash, randomUUID } from 'node:crypto'
import { botHomeMailbox } from '../../../../bots/bot-home-mail'
import { mintAgentSessionOperationId } from '../../mailbox/structured-pointer/structured-pointer-operation-id'
import type { OrchestrationDb } from '../orchestration-db'
import type { MessageRow } from '../orchestration-records'
import { runLifecycleWriteTransaction } from '../lifecycle-write-transaction-runner'
import { INSERT_HOME_EVENT } from './schema'

/** Queues mail stored for a Bot's Home. The caller's write also stores or re-addresses the mail. */
export function insertHomeMail(
  db: OrchestrationDb,
  botId: string,
  message: MessageRow,
  images: readonly string[] = []
): void {
  if (message.to_handle !== botHomeMailbox(botId)) {
    throw new Error('Bot inbox mail has no matching mailbox')
  }
  const topic = message.type === 'status' && message.from_handle.startsWith('topic:')
  const body = [
    `Message ${message.id} from ${message.from_handle} (${message.type})`,
    message.subject,
    message.body,
    ...images
  ].join('\n')
  db.db
    .prepare(INSERT_HOME_EVENT)
    .run(
      randomUUID(),
      botId,
      topic ? 'topic' : 'mail',
      message.id,
      mintAgentSessionOperationId(Date.now()),
      message.id,
      body,
      createHash('sha256').update(body).digest('hex'),
      0
    )
}

/** Mail no one has read in these mailboxes, oldest first. A Worker's report is left out: its receipt
 *  already follows the Bot to its next Home. */
export function listUnreadChatMail(
  db: OrchestrationDb,
  mailboxes: readonly string[]
): MessageRow[] {
  return db.db
    .prepare(
      `SELECT id FROM messages WHERE to_handle IN (SELECT value FROM json_each(?)) AND read = 0
         AND delivery_contract = 'current_delivery' AND type <> 'heartbeat'
         AND NOT EXISTS (SELECT 1 FROM worker_report_receipts r WHERE r.message_id = messages.id)
       ORDER BY sequence`
    )
    .all(JSON.stringify(mailboxes))
    .flatMap(({ id }) => (typeof id === 'string' ? (db.getMessageById(id) ?? []) : []))
}

/** Re-addresses unread mail to the Bot's Home and queues it there, all in one write. A message has one
 *  mailbox, so a second run finds nothing to move and a card still naming the old one is stale. */
export function moveUnreadChatMail(
  db: OrchestrationDb,
  botId: string,
  mail: readonly { id: string; images: readonly string[] }[]
): void {
  runLifecycleWriteTransaction(db.db, 'move_chat_mail_home', () => {
    const readdress = db.db.prepare(
      `UPDATE messages SET to_handle = ?, delivered_at = NULL, pointer_pty_id = NULL,
         pointer_process_incarnation = NULL, whole_offer_operation_id = NULL
       WHERE id = ? AND read = 0`
    )
    // The old Chat may have been pointed at a question it never read. Whoever reads it now takes it.
    const untake = ['bot_requests', 'question_threads'].map((table) =>
      db.db.prepare(`UPDATE ${table} SET taken_by = NULL, awaiting = NULL WHERE message_id = ?`)
    )
    for (const { id, images } of mail) {
      if (readdress.run(botHomeMailbox(botId), id).changes === 0) {
        continue
      }
      untake.forEach((statement) => statement.run(id))
      const moved = db.getMessageById(id)
      if (moved) {
        insertHomeMail(db, botId, moved, images)
      }
    }
  })
}
