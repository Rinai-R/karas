import * as z from 'zod'
import { chatPaneKey } from '../../../src/shared/agent-session/view/chat-pane-address'
import { readAgentSessionErrorRefusal } from '../../../src/shared/agent-session/failures/agent-session-write-failure'
import { translate } from '../i18n/mobile-i18n'
import { randomV4Uuid } from '../platform/random-v4-uuid'
import { hostConnectionEpoch } from '../query/host-status-query'
import { mobileAgentSessionRefusalText } from '../session/native-chat/agent-session/mobile-agent-session-refusal-text'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { bindDeferredRpcOperation, defineRpcOperation } from '../transport/rpc/rpc-operation'
import { rpcResultVariant } from '../transport/rpc/rpc-operation-result-reader'
import { RpcRefusedError } from '../transport/rpc/rpc-refused-error'
import type { SendRequestOptions } from '../transport/rpc/unvalidated-rpc-request-port'
import { readListedHostBots } from './host-bot-store'
import { botHomeWorktreeId, ensureBotHomeChat, type HostBot } from './host-bots-read'

const generation = z.number().int().nonnegative()
const identity = z.string().min(1)
const homeOpen = bindDeferredRpcOperation(
  defineRpcOperation({
    name: 'bots.home.open',
    method: 'bots.home.open',
    acceptance: 'require-result-or-throw-message',
    barrier: 'after-caller-barrier',
    read: rpcResultVariant(
      'bot-home',
      z.discriminatedUnion('surface', [
        z.object({ surface: z.literal('chat'), sessionId: identity, generation }),
        z.object({
          surface: z.literal('tui'),
          worktreeId: identity,
          paneKey: identity,
          handle: identity,
          generation
        })
      ])
    )
  })
)

export type BotHomeTarget =
  | { worktreeId: string; paneKey?: string; surface: 'chat' | 'tui' }
  | { refusal: string }
  | { superseded: true }

/** Only a missing method on a known Chat host permits an older opening path. */
export async function resolveBotHome(
  client: RpcClient,
  key: string,
  bot: HostBot,
  options?: SendRequestOptions
): Promise<BotHomeTarget> {
  const epoch = hostConnectionEpoch(client)
  const send = { failWhenDisconnected: true, ...options }
  const latest = () => readListedHostBots(key).find((entry) => entry.id === bot.id)
  const current = () => !send.signal?.aborted && hostConnectionEpoch(client) === epoch
  const worktreeId = botHomeWorktreeId(bot)
  const surface = latest()?.surface ?? bot.surface ?? 'chat'
  if (surface !== 'chat' && surface !== 'tui') {
    return {
      refusal: translate(
        'home.conversation.update',
        'Update the desktop app to use the new bot home.'
      )
    }
  }
  try {
    const target = homeOpen.interpret(
      await homeOpen.request(client, { botId: bot.id, requestId: randomV4Uuid() }, send)
    )
    const known = latest()
    if (!current() || target.generation < Math.max(bot.generation ?? 0, known?.generation ?? 0)) {
      return { superseded: true }
    }
    return target.surface === 'tui'
      ? { surface: 'tui', worktreeId: target.worktreeId, paneKey: target.paneKey }
      : { surface: 'chat', worktreeId, paneKey: chatPaneKey(target.sessionId) }
  } catch (error) {
    if (!current()) {
      return { superseded: true }
    }
    const refusal = readAgentSessionErrorRefusal(error)
    if (refusal) {
      return { refusal: mobileAgentSessionRefusalText(refusal, translate) }
    }
    if (error instanceof RpcRefusedError) {
      if (error.code === 'method_not_found') {
        if (
          (bot.surface ?? 'chat') === 'chat' &&
          (latest()?.surface ?? 'chat') === 'chat' &&
          bot.generation === undefined &&
          latest()?.generation === undefined
        ) {
          const legacy = await ensureBotHomeChat(client, bot.id, send)
          if (!current() || latest()?.surface === 'tui') {
            return { superseded: true }
          }
          return legacy.refusal
            ? { refusal: legacy.refusal }
            : {
                surface: 'chat',
                worktreeId,
                paneKey: legacy.sessionId ? chatPaneKey(legacy.sessionId) : undefined
              }
        }
        return {
          refusal: translate(
            'bots.surface.update',
            'Update Karas on this computer to use Terminal.'
          )
        }
      }
      if (
        /permission|denied|forbidden|unauthori[sz]ed|only the owner/i.test(
          `${error.code} ${error.message}`
        )
      ) {
        return {
          refusal: translate(
            'bots.surface.access',
            'Allow terminal access on the paired computer, then try again.'
          )
        }
      }
      if (error.message) {
        return { refusal: error.message }
      }
    }
    return {
      refusal: translate('home.conversation.unavailable', 'Unable to open this conversation.')
    }
  }
}
