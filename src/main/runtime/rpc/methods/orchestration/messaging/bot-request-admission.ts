import { isBotGroupMemberSession } from '../../../../../../shared/bots/bot-group'
import { turnActsForOwner } from '../../../../../bots/bot-request-asker'
import {
  BOT_REQUEST_TYPE_REFUSAL,
  botNotFound,
  botRequestRefusal,
  isBotRequestPurpose
} from '../../../../../bots/bot-request-policy'
import { OrchestrationError } from '../../../../orchestration/orchestration-error'
import { refuse } from './bot-recipient'
import type { SendBotRequestArgs } from './bot-request-send-args'
import { resolveBareOrchestrationRecipient } from './recipient-routing'

/** Repeat at commit because the recipient or its permissions may change during a lookup. */
export function checkBotRequest(args: SendBotRequestArgs, landsInOtherChat: boolean) {
  const { runtime, receiving, acting, params, teammate } = args
  const bot = runtime.bots.list().find((entry) => entry.id === receiving.bot.id)
  const inGroup = isBotGroupMemberSession(acting.sessionId)
  const refusal = bot
    ? botRequestRefusal({
        enabled: runtime.bots.enabled(),
        target: bot,
        senderBotId: acting.bot?.id ?? null,
        toOtherChat: landsInOtherChat,
        type: params.type,
        fromWorker: acting.worker !== undefined,
        inGroup
      })
    : botNotFound(receiving.bot.name, runtime.bots.list())
  if (refusal || !bot || !isBotRequestPurpose(params.type)) {
    return refuse(refusal ?? BOT_REQUEST_TYPE_REFUSAL)
  }
  if (
    bot.surface === 'tui' &&
    (teammate ||
      bot.shareViewer ||
      receiving.newChat ||
      receiving.via !== 'alias' ||
      inGroup ||
      !turnActsForOwner(acting.turn))
  ) {
    throw new OrchestrationError('invalid_argument', 'This message requires its original Bot chat.')
  }
  return { bot, purpose: params.type }
}

export function botRequestRecipient(args: SendBotRequestArgs, address: string, terminal: boolean) {
  if (terminal) {
    return { to: address, runId: undefined }
  }
  if (address.startsWith('run:') && args.receiving.via === 'address') {
    return { to: address, runId: address.slice('run:'.length) }
  }
  const recipient = resolveBareOrchestrationRecipient({
    runtime: args.runtime,
    db: args.db,
    handle: address,
    senderRunId: args.senderRunId,
    senderCoordinates: (runId) => args.db.getCoordinatedRun(args.sender, runId) !== undefined
  })
  if (!recipient.ok) {
    throw new OrchestrationError(recipient.code, recipient.message)
  }
  return recipient
}
