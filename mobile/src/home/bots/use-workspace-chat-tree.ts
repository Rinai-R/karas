import { useEffect, useState } from 'react'
import { AppState } from 'react-native'
import { BOT_WORK_KINDS } from '../../../../src/shared/bots/bot-change-scope'
import { startHostBotRefresh } from '../../bots/host-bot-refresh'
import { usePhoneBotChatTree } from '../../bots/use-phone-bot-chat-tree'
import type { RpcClient } from '../../transport/rpc/rpc-client-contract'

export function useWorkspaceChatTree(
  client: RpcClient | null,
  botId: string,
  showing: boolean,
  local: boolean
) {
  const [reads, setReads] = useState(0)
  const tree = usePhoneBotChatTree({ client, botId, showing, reads })
  useEffect(() => {
    if (!showing || !client) {
      return
    }
    // The tree already reads on mount and on focus. Subscribe only for subsequent changes.
    let initial = true
    const stop = startHostBotRefresh({
      client,
      appState: AppState,
      interest: () => ({ botId, kinds: BOT_WORK_KINDS }),
      eventsFromThisHost: local,
      listed: () => true,
      refresh: () => {
        if (!initial) {
          setReads((value) => value + 1)
        }
      }
    })
    initial = false
    return stop
  }, [showing, client, local, botId])
  return tree
}
