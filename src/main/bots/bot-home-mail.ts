import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { AcceptedBotHomeEvent } from '../runtime/orchestration/db/bot-home/event-types'

/** Independent of both the previous Chat and a terminal's replaceable process handle. */
export function botHomeMailbox(botId: string): string {
  return `bot-home:${botId}`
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
