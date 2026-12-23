import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { AcceptedBotHomeEvent } from '../runtime/orchestration/db/bot-home/event-types'
import { insertBotHomeEvent } from '../runtime/orchestration/db/bot-home/events'
import type { OrchestrationDb } from '../runtime/orchestration/db/orchestration-db'

/** Independent of both the previous Chat and a terminal's replaceable process handle. */
export function botHomeMailbox(botId: string): string {
  return `bot-home:${botId}`
}

/** Called inside the bot request savepoint, including the peer conversation link, before waking. */
export function storeBotHomeMail(
  db: OrchestrationDb,
  botId: string,
  messageId: string,
  images?: readonly string[]
): void {
  const message = db.getMessageById(messageId)
  if (message?.to_handle !== botHomeMailbox(botId)) {
    throw new Error('Bot inbox mail has no matching mailbox')
  }
  const topic = message.type === 'status' && message.from_handle.startsWith('topic:')
  insertBotHomeEvent(db.db, {
    botId,
    source: topic ? 'topic' : 'mail',
    // Topic senders derive this id from the topic, event and member, including over peer mail.
    sourceKey: messageId,
    messageId,
    body: [
      `Message ${messageId} from ${message.from_handle} (${message.type})`,
      message.subject,
      message.body,
      ...(images ?? [])
    ].join('\n')
  })
}

export function isBotHomeMailCurrent(
  runtime: OrcaRuntimeService,
  event: Pick<AcceptedBotHomeEvent, 'sourceKey' | 'messageId' | 'botId'>
): boolean {
  const db = runtime.getOrchestrationDb()
  const bot = runtime.bots.list().find((entry) => entry.id === event.botId)
  return Boolean(
    bot &&
    !bot.shareViewer &&
    event.sourceKey === event.messageId &&
    db.getBotRequest(event.messageId)?.to_bot_id === bot.id &&
    db.areUnreadMessages(botHomeMailbox(bot.id), [event.messageId])
  )
}

export async function settleBotHomeTopic(
  runtime: OrcaRuntimeService,
  event: AcceptedBotHomeEvent
): Promise<void> {
  const db = runtime.getOrchestrationDb()
  const message = db.getMessageById(event.messageId)
  if (
    (event.source !== 'topic' && event.source !== 'mail') ||
    event.sourceKey !== event.messageId ||
    message?.to_handle !== botHomeMailbox(event.botId) ||
    db.getBotRequest(event.messageId)?.to_bot_id !== event.botId
  ) {
    throw new Error('Bot inbox receipt does not match its mail')
  }
  if (!message.read) {
    db.markAsReadAndDelivered([message.id], { kind: 'karas' })
  }
}
