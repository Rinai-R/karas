import { useEffect, useMemo } from 'react'
import type { ExecutionHostId } from '../../../src/shared/execution-host/execution-host'
import { useHostBotsEntry } from '../bots/host-bot-store'
import { hostBotsKey, readHostBots } from '../bots/host-bots-read'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import type { MobileAutomation } from './automation-reply-schema'
import { savedBotTarget } from './bot-automation-edit-draft'

export function useAutomationBots(
  hostId: string,
  executionHost: ExecutionHostId | undefined,
  client: RpcClient | null,
  enabled: boolean
) {
  const key = hostBotsKey(hostId, executionHost)
  const bots = useHostBotsEntry(enabled ? key : null)?.bots
  useEffect(() => {
    if (enabled && client && !bots) {
      void readHostBots(client, key)
    }
  }, [client, key, enabled, bots])
  return useMemo(() => {
    const byId = new Map(bots?.map((bot) => [bot.id, bot]))
    return {
      bots,
      forAutomation: (automation: MobileAutomation) => {
        const target = automation.bot ? savedBotTarget(automation) : null
        return target ? byId.get(target.botId) : undefined
      }
    }
  }, [bots])
}
