import type { Bot } from '../../shared/bot-types'
import { getRequiredStringFlag } from '../arguments/flags'
import { applyBotAgentSetupEdit, getBotAgentSetupEdit } from '../automations/automation-bot-create'
import type { CommandHandler } from '../dispatch/dispatch'
import { printResult } from '../output/command-result-output'
import { RuntimeClientError } from '../runtime/connection/types'
import { callBots, findBot } from './bot'
import { applyOwnerChange, closeOptions, explainSwitchError } from './bot-surface'

export const BOT_SET_HANDLERS: Record<string, CommandHandler> = {
  'bot set': async (context) => {
    const { flags, client, json } = context
    const close = closeOptions(flags)
    const selector = getRequiredStringFlag(flags, 'bot')
    const edit = getBotAgentSetupEdit(flags)
    if (edit?.kind !== 'set') {
      throw new RuntimeClientError('invalid_argument', 'Pass --model, --effort or both.')
    }

    const bot = await findBot(client, selector)
    const launch = applyBotAgentSetupEdit(bot, edit)?.launch
    if (
      !launch ||
      (flags.has('model') && launch.model !== flags.get('model')) ||
      (flags.has('effort') && launch.options?.effort !== flags.get('effort'))
    ) {
      throw new RuntimeClientError('invalid_argument', 'Invalid launch choice')
    }

    const params = {
      botId: bot.id,
      updates: { launch },
      ...(bot.surface === 'tui' ? { expectedGeneration: bot.generation ?? 0 } : {}),
      ...close
    }
    if (close.confirmClose) {
      return applyOwnerChange(context, { method: 'bots.update', params })
    }
    const result = await callBots<{ bot: Bot }>(client, 'bots.update', params).catch(
      (error: unknown) => {
        if (
          error instanceof RuntimeClientError &&
          (error.message === 'close_required' || error.message === 'conflict')
        ) {
          return explainSwitchError(client, bot.id, error)
        }
        throw error
      }
    )
    printResult(result, json, ({ bot: updated }) => {
      const model = updated.launch?.model ?? 'the default model'
      const effort = updated.launch?.options?.effort
      const effortNote = effort ? ` (effort ${effort})` : ''
      return `Updated ${updated.name} to use ${model}${effortNote}. On hosts that sync bot settings to open chats, chats using its defaults switch on their next turn.`
    })
  }
}
