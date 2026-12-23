// @protected-copy scope=file
import { useCallback, useContext } from 'react'
import { toast } from 'sonner'
import { ConfirmationDialogContext } from '@/components/dismiss/confirmation/confirmation-dialog-context'
import { useTranslate } from '@/i18n/use-translate'
import { updateBot } from '@/lib/bot-catalog'
import { readHostBots } from '@/lib/bot-catalog-snapshot'
import { supportsBotTui, type Bot } from '../../../../shared/bot-types'
import type { BotUpdateParams } from '../../../../shared/rpc-contract/bots-params'
import { botErrorMessage } from './bot-presentation'
import { updateBotReporting } from './bot-update-reporting'

type Changes = BotUpdateParams['updates']

export async function saveBotHomeChange(
  bot: Bot,
  updates: Changes,
  confirm: (current: Bot) => Promise<boolean>
): Promise<Bot | null> {
  const expectedGeneration = bot.generation ?? 0
  try {
    return await updateBot(bot, updates, { expectedGeneration })
  } catch (error) {
    if (!(error instanceof Error && error.message === 'close_required')) {
      throw error
    }
  }
  const current = readHostBots(bot.hostId).find((entry) => entry.id === bot.id)
  if (!current || (current.generation ?? 0) !== expectedGeneration) {
    throw new Error('conflict')
  }
  if (!(await confirm(current))) {
    return null
  }
  return updateBot(bot, updates, { confirmClose: true, expectedGeneration })
}

export function useBotSettingsUpdate(bot: Bot): (updates: Changes) => Promise<Bot | null> {
  const confirm = useContext(ConfirmationDialogContext)
  const t = useTranslate()
  return useCallback(
    async (updates: Changes) => {
      if (
        updates.surface === undefined &&
        (bot.surface !== 'tui' ||
          !('agent' in updates || 'launch' in updates || 'permissionMode' in updates))
      ) {
        return updateBotReporting(bot, updates)
      }
      if (bot.shareViewer || !confirm) {
        return null
      }
      if (
        (updates.surface ?? bot.surface) === 'tui' &&
        !supportsBotTui(updates.agent ?? bot.agent)
      ) {
        toast.error(
          t(
            'bots.surface.agent',
            'Terminal requires an agent that can confirm messages. Choose Claude or omp.'
          )
        )
        return null
      }
      try {
        return await saveBotHomeChange(bot, updates, (current) =>
          confirm({
            title: t('bots.surface.confirm', 'Close the current session for {{name}}?', {
              name: current.name
            }),
            description: t(
              'bots.surface.warning',
              'This stops active work and may discard unsent drafts. History and pending messages are kept.'
            ),
            details:
              current.homeState?.phase === 'busy'
                ? t('bots.surface.busy', 'The agent is working.')
                : undefined,
            confirmLabel: t('bots.surface.apply', 'Close and apply'),
            initialFocus: 'cancel',
            aboveMenus: true,
            surface: 'security'
          })
        )
      } catch (error) {
        toast.error(
          error instanceof Error && error.message === 'conflict'
            ? t(
                'bots.surface.conflict',
                'Home changed on another device. Review the current settings and try again.'
              )
            : botErrorMessage(error)
        )
        return null
      }
    },
    [bot, confirm, t]
  )
}
