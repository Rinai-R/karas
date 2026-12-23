import { useState } from 'react'
import type { BotUpdateParams } from '../../../src/shared/rpc-contract/bots-params'
import { useHostUpdateToast } from '../host-update-notice/HostUpdateNotice'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { saveBotSettings } from './bot-sheet-operations'
import { useHostBotsEntry } from './host-bot-store'
import { ensureBotHomeChat } from './host-bots-read'
import { botSaveErrorMessage } from './mobile-bot-sheet-copy'
import type { RouteBot } from './use-route-bot'

export function useBotSettingsSave(props: {
  routeBot: RouteBot
  client: RpcClient | null
  hostName: string
  online: boolean
  showToast: (message: string, durationMs?: number) => void
}) {
  const { bot, applyBot } = props.routeBot
  const t = useMobileTranslation()
  const hostUpdateLine = useHostUpdateToast().message
  const [saving, setSaving] = useState(false)
  const [pendingClose, setPendingClose] = useState<BotUpdateParams | null>(null)
  const supportsTerminal = useHostBotsEntry(props.routeBot.hostKey)?.botTui === true
  const locked = saving || !props.online
  const errorMessage = (error: unknown) => botSaveErrorMessage(error, props.hostName)

  const submit = async (request: BotUpdateParams): Promise<boolean> => {
    if (!props.client || locked || request.botId !== bot.id) {
      return false
    }
    setSaving(true)
    try {
      const reply = await saveBotSettings(props.client, request)
      if (reply.kind === 'confirm') {
        setPendingClose({ ...request, confirmClose: true, expectedGeneration: bot.generation ?? 0 })
        return false
      }
      if (reply.kind === 'conflict') {
        props.routeBot.refresh()
        props.showToast(
          t('bots.surface.changed', 'This bot changed. Review its settings and try again.'),
          3000
        )
        return false
      }
      applyBot(reply.bot)
      if (request.updates.agent && (reply.bot.surface ?? 'chat') === 'chat') {
        const { refusal } = await ensureBotHomeChat(props.client, bot.id, undefined, hostUpdateLine)
        if (refusal) {
          props.showToast(refusal, 3000)
        }
      }
      return true
    } catch (error) {
      props.showToast(errorMessage(error), 1800)
      return false
    } finally {
      setSaving(false)
    }
  }
  const save = (updates: BotUpdateParams['updates']) => {
    const changesHome =
      updates.surface !== undefined ||
      updates.agent !== undefined ||
      updates.permissionMode !== undefined ||
      updates.launch !== undefined
    return submit({
      botId: bot.id,
      updates,
      ...(supportsTerminal && changesHome ? { expectedGeneration: bot.generation ?? 0 } : {})
    })
  }
  const cancelClose = () => setPendingClose(null)
  const confirmClose = () => {
    if (pendingClose && !locked) {
      cancelClose()
      void submit(pendingClose)
    }
  }
  return {
    save,
    setSaving,
    locked,
    errorMessage,
    pendingClose,
    cancelClose,
    confirmClose,
    supportsTerminal
  }
}
