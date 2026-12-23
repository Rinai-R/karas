import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { sessionMailTaker, type MailTaker } from '../runtime/orchestration/db/messages/mail-taker'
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
  const request = db.getBotRequest(event.messageId)
  return Boolean(
    bot &&
    !bot.shareViewer &&
    event.sourceKey === event.messageId &&
    // Mail moved here from a Chat may be an answer or a Run's mail, which has no request.
    (!request || request.to_bot_id === bot.id) &&
    db.areUnreadMessages(botHomeMailbox(bot.id), [event.messageId])
  )
}

const CHAT_CLAIM = 'chat:'
/** How a Chat claims an event a terminal left behind; `takerOf` reads it back. */
export function chatClaim(sessionId: string): string {
  return `${CHAT_CLAIM}${sessionId}`
}

/** The process or conversation that read the mail, so its asker waits for that turn's end. */
function takerOf({ handle, incarnation }: AcceptedBotHomeEvent): MailTaker {
  if (handle) {
    return { kind: 'terminal', handle }
  }
  if (!incarnation?.startsWith(CHAT_CLAIM)) {
    throw new Error('Bot inbox receipt names no reader')
  }
  return sessionMailTaker(incarnation.slice(CHAT_CLAIM.length))
}

export async function settleBotHomeTopic(
  runtime: OrcaRuntimeService,
  event: AcceptedBotHomeEvent
): Promise<void> {
  const db = runtime.getOrchestrationDb()
  const message = db.getMessageById(event.messageId)
  const request = db.getBotRequest(event.messageId)
  if (
    (event.source !== 'topic' && event.source !== 'mail') ||
    event.sourceKey !== event.messageId ||
    message?.to_handle !== botHomeMailbox(event.botId) ||
    (request && request.to_bot_id !== event.botId)
  ) {
    throw new Error('Bot inbox receipt does not match its mail')
  }
  if (!message.read) {
    db.markAsReadAndDelivered([message.id], takerOf(event))
  }
}
