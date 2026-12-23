import { useCallback, useEffect, useRef } from 'react'
import { resolveBotHome } from './bot-home-target'
import {
  LOCAL_EXECUTION_HOST_ID,
  type ExecutionHostId
} from '../../../src/shared/execution-host/execution-host'
import { useOpenMobileSession } from '../session/use-open-mobile-session'
import { useRpcClientContext } from '../transport/connection/client-context'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { scopeRpcClientToExecutionHost } from '../worktree/execution-hosts/execution-host-scoped-rpc-client'
import { botHomeWorktreeId, hostBotsKey, type HostBot } from './host-bots-read'
import { Alert } from 'react-native'
import { botItemPaneKey } from '../../../src/shared/bots/bot-notification-pane-keys'
import { translate } from '../i18n/mobile-i18n'
import { botLinkUnreachableLine } from './bot-link-copy'
import { getUiIntlLocale } from '../i18n/ui-intl-locale'
import { readBotItemNumberTarget } from './items/bot-item-number-open'

/** Where a bot runs: the paired computer that reaches it, and the server it relays, if any. */
export type BotHomePlace = { pairedHostId: string; executionHost: ExecutionHostId }

/** The route to a computer: its paired host's client, scoped to the server it relays. */
export function botPlaceClient(paired: RpcClient, place: BotHomePlace): RpcClient {
  return place.executionHost === LOCAL_EXECUTION_HOST_ID
    ? paired
    : scopeRpcClientToExecutionHost(paired, place.executionHost)
}

type OpenBotHomeOptions = {
  homeDraft?: string
  current?: () => boolean
  item?: number
  /** An existing pane in the bot's home (such as the side chat or thread a row previewed); opens it directly without ensuring Home Chat. */
  paneKey?: string
  /** The bots the computer lists, for an item another of them owns; one it doesn't list isn't there. */
  hostBots?: readonly HostBot[]
}

export type OpenBotHome = (place: BotHomePlace, bot: HostBot, options?: OpenBotHomeOptions) => void

/** Resolve Home on each visit. An explicit item or history pane never starts a Home. */
export function useOpenBotHome({ standalone = false } = {}): OpenBotHome {
  const openMobileSession = useOpenMobileSession()
  const clients = useRpcClientContext()
  const sequence = useRef(0)
  useEffect(
    () => () => {
      sequence.current += 1
    },
    []
  )
  return useCallback(
    (place: BotHomePlace, bot: HostBot, options: OpenBotHomeOptions = {}) => {
      const { homeDraft, current, item, paneKey, hostBots = [] } = options
      const attempt = ++sequence.current
      const active = () => sequence.current === attempt && current?.() !== false
      const openHome = (
        targetPaneKey?: string,
        home: HostBot = bot,
        worktreeId = botHomeWorktreeId(home)
      ) =>
        openMobileSession({
          hostId: place.pairedHostId,
          worktreeId,
          name: home.name,
          ...(targetPaneKey ? { paneKey: targetPaneKey } : {}),
          standalone,
          ...(homeDraft && item === undefined ? { homeDraft } : {}),
          ...(place.executionHost === LOCAL_EXECUTION_HOST_ID
            ? {}
            : { executionHost: place.executionHost })
        })
      if (!active()) {
        return
      }
      if (paneKey && item === undefined && !homeDraft) {
        openHome(paneKey)
        return
      }
      const retry = (message: string) => {
        Alert.alert(bot.name, message, [
          { text: translate('common.cancel', 'Cancel'), style: 'cancel' },
          { text: translate('common.retry', 'Retry'), onPress: () => run() }
        ])
      }
      const run = () => {
        if (!active()) {
          return
        }
        const client = clients
          .getAllClients()
          .find((entry) => entry.hostId === place.pairedHostId)?.client
        if (!client || client.getState() !== 'connected') {
          client?.notifyDemand?.()
          retry(botLinkUnreachableLine(translate, [], getUiIntlLocale()))
          return
        }
        const scoped = botPlaceClient(client, place)
        if (item !== undefined) {
          void readBotItemNumberTarget(scoped, item, bot, () => hostBots, translate).then(
            (target) => {
              if (!active()) {
                return
              }
              if (target.kind === 'failed') {
                Alert.alert(target.line)
                return
              }
              openHome(botItemPaneKey(target.uid), target.panel)
            }
          )
          return
        }
        const key = hostBotsKey(place.pairedHostId, place.executionHost)
        void resolveBotHome(scoped, key, bot).then((target) => {
          if (!active()) {
            return
          }
          if ('superseded' in target) {
            retry(
              translate(
                'bots.surface.changed',
                'This bot changed. Review its settings and try again.'
              )
            )
            return
          }
          if ('refusal' in target) {
            retry(target.refusal)
            return
          }
          openHome(target.paneKey, bot, target.worktreeId)
        })
      }
      run()
    },
    [clients, openMobileSession, standalone]
  )
}
