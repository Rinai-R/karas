import { readInjectedBotToken } from '../../shared/agent-session/lifecycle/launch/agent-session-caller-env'
import { getPresentStringFlag, getRequiredStringFlag } from '../arguments/flags'
import type { CommandHandler, HandlerContext } from '../dispatch/dispatch'
import { printResult } from '../output/command-result-output'
import { RuntimeClientError } from '../runtime/connection/types'

type InboxMessage = { id: string; source: string; messageId: string; body: string } & (
  | { nextCursor: string }
  | { receipt: string }
)
type Accepted = { id: string; acceptedAt: number }

function inboxCaller({ flags, client }: HandlerContext) {
  const botToken = readInjectedBotToken()
  if (!botToken || client.isRemote) {
    throw new RuntimeClientError('invalid_argument', 'Use the bot’s own local terminal Home.')
  }
  return { id: getRequiredStringFlag(flags, 'id'), botToken }
}

export const BOT_INBOX_HANDLERS: Record<string, CommandHandler> = {
  'bot inbox read': async (context) => {
    const cursor = getPresentStringFlag(context.flags, 'cursor')
    const response = await context.client.call<InboxMessage>('bots.inbox.read', {
      ...inboxCaller(context),
      ...(cursor ? { cursor } : {})
    })
    // Escape control characters and put the receipt after the complete body in both output modes.
    const { id, source, messageId, body } = response.result
    const result = {
      id,
      source,
      messageId,
      body,
      ...('nextCursor' in response.result
        ? { nextCursor: response.result.nextCursor }
        : { receipt: response.result.receipt })
    }
    printResult({ ...response, result }, context.json, (value) => JSON.stringify(value, null, 2))
  },
  'bot inbox ack': async (context) => {
    const response = await context.client.call<Accepted>('bots.inbox.ack', {
      ...inboxCaller(context),
      receipt: getRequiredStringFlag(context.flags, 'receipt')
    })
    printResult(response, context.json, ({ id }) => `Acknowledged ${id}.`)
  },
  'bot inbox reply': async (context) => {
    const response = await context.client.call<Accepted>('bots.inbox.reply', {
      ...inboxCaller(context),
      reply: getRequiredStringFlag(context.flags, 'reply')
    })
    printResult(response, context.json, ({ id }) => `Replied to ${id}.`)
  }
}
