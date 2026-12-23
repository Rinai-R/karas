import {
  BotInboxAck,
  BotInboxRead,
  BotInboxReply
} from '../../../../shared/rpc-contract/bots-inbox-params'
import { finishBotAutomation } from '../../../bots/bot-home-automation'
import { admitBotHome, isBotHomeSwitching } from '../../../bots/bot-home-guard'
import {
  botHomeEventAccepted,
  botHomeEventWanted,
  type BotHomeEvent
} from '../../../bots/bot-home-inbox'
import { inboxStore } from '../../../bots/bot-home-inbox-store'
import { botHomePage, validBotHomeReceipt } from '../../../bots/bot-home-receipt'
import { findBotTerminalCaller, getBotTerminal } from '../../../bots/bot-home-terminal'
import type { InboxCaller } from '../../orchestration/db/bot-home/event-types'
import { defineMethod, InvalidArgumentError, type RpcContext } from '../core'

function deny(): never {
  throw new InvalidArgumentError('bot_inbox_access_denied')
}

function callerOf(ctx: RpcContext, token: string) {
  const { runtime } = ctx
  if (
    ctx.caller?.kind !== 'local-cli' ||
    ctx.pairedDeviceId !== undefined ||
    ctx.plugin ||
    (ctx.callerScope && ctx.callerScope.kind !== 'owner') ||
    !runtime.bots.enabled()
  ) {
    return deny()
  }
  const caller = findBotTerminalCaller(runtime, token)
  const bot = caller && runtime.bots.list().find((entry) => entry.id === caller.botId)
  if (
    !caller ||
    !bot ||
    bot.paused ||
    bot.shareViewer ||
    bot.surface !== 'tui' ||
    isBotHomeSwitching(bot.id)
  ) {
    return deny()
  }
  const active = getBotTerminal(runtime, bot)
  if (
    !active ||
    caller.handle !== active.handle ||
    caller.generation !== active.generation ||
    caller.incarnation !== active.incarnation
  ) {
    return deny()
  }
  return caller
}

function withEvent<T>(
  ctx: RpcContext,
  params: { id: string; botToken: string },
  action: (event: BotHomeEvent, caller: InboxCaller) => T | Promise<T>
): Promise<T> {
  const caller = callerOf(ctx, params.botToken)
  return admitBotHome(caller.botId, async () => {
    const event = await inboxStore(ctx.runtime, { kind: 'read', caller, id: params.id })
    if (!event || !(await botHomeEventWanted(ctx.runtime, event))) {
      return deny()
    }
    const current = callerOf(ctx, params.botToken)
    if (
      current.botId !== caller.botId ||
      current.generation !== caller.generation ||
      current.incarnation !== caller.incarnation ||
      current.handle !== caller.handle
    ) {
      return deny()
    }
    return action(event, current)
  })
}

export const botInboxMethods = [
  defineMethod({
    name: 'bots.inbox.read',
    permission: 'workspace',
    share: 'not-shared',
    params: BotInboxRead,
    handler: (params, ctx) =>
      withEvent(ctx, params, (event) => botHomePage(event, params.cursor) ?? deny())
  }),
  defineMethod({
    name: 'bots.inbox.ack',
    permission: 'workspace',
    share: 'not-shared',
    params: BotInboxAck,
    handler: (params, ctx) =>
      withEvent(ctx, params, async (event, caller) => {
        if (!validBotHomeReceipt(event, params.receipt)) {
          return deny()
        }
        const acceptedAt = await inboxStore(ctx.runtime, {
          kind: 'ack',
          caller,
          id: event.id,
          attempt: event.attempt
        })
        if (acceptedAt === null) {
          return deny()
        }
        botHomeEventAccepted(ctx.runtime, caller.botId, event.id)
        return { id: event.id, acceptedAt }
      })
  }),
  defineMethod({
    name: 'bots.inbox.reply',
    permission: 'workspace',
    share: 'not-shared',
    params: BotInboxReply,
    handler: (params, ctx) =>
      withEvent(ctx, params, async (event) => {
        if (event.source !== 'automation' || event.acceptedAt === null) {
          return deny()
        }
        await finishBotAutomation(
          ctx.runtime,
          { ...event, acceptedAt: event.acceptedAt },
          params.reply
        )
        return { id: event.id, acceptedAt: event.acceptedAt }
      })
  })
]
