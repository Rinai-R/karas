import { getRequiredStringFlag } from '../arguments/flags'
import type { CommandHandler } from '../dispatch/dispatch'
import { applyOwnerChange, closeOptions, surfaceFlag } from './bot-surface'

export const BOT_UPDATE_HANDLERS: Record<string, CommandHandler> = {
  'bot update': async (context) => {
    const { flags } = context
    const botId = getRequiredStringFlag(flags, 'id')
    const surface = surfaceFlag(flags)
    await applyOwnerChange(context, {
      method: 'bots.update',
      params: { botId, updates: { surface }, ...closeOptions(flags) }
    })
  }
}
