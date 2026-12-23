// `bots.create`: the owner's New bot, or an exact CLI request approved in Karas.
import { BotOwnerCreate } from '../../../../shared/rpc-contract/bots-params'
import { requireBotOwner } from './bot-owner-confirmation'
import { botFirstKickoff } from '../../../../shared/bots/bot-import'
import { botMadeForWorkspacesKickoff } from '../../../../shared/bots/bot-made-for-workspaces'
import { runtimeBotChats } from '../../../bots/bot-chat-session'
import { sendBotSetupHome } from './bots-setup-home'
import { createBotFromShare } from '../../../bots/sharing/bot-share-create'
import { botTemplateCreation, createBotFromTemplate } from '../../../bots/bot-template-create'
import { botShareCreateDeps } from './bots-share-create-deps'
import { defineMethod, InvalidArgumentError } from '../core'

export const BOT_CREATE_METHOD = defineMethod({
  name: 'bots.create',
  permission: 'workspace',
  share: 'not-shared',
  params: BotOwnerCreate,
  handler: async (input, context) => {
    const { runtime } = context
    requireBotOwner('bots.create', input, context)
    runtime.bots.assertEnabled()
    const { fromOffer, fromShare, fromTemplate, ownerConfirmation: _approval, ...params } = input
    let bot
    let existing = false
    if (fromShare) {
      bot = await createBotFromShare(botShareCreateDeps(runtime), { ...params, fromShare })
    } else if (fromOffer) {
      if (!runtime.bots.list().some((entry) => entry.id === fromOffer.botId)) {
        throw new InvalidArgumentError('The bot that proposed this bot is gone.')
      }
      // A template offer is still made once per card, its package installed in that same step.
      const template = fromTemplate
        ? botTemplateCreation(botShareCreateDeps(runtime), { ...params, fromTemplate })
        : null
      const made = await runtime.bots.createFromOffer(
        { ...(template?.params ?? params), fromOffer },
        template?.origin,
        template?.finish
      )
      if (!made.bot) {
        throw new InvalidArgumentError('A bot was already created from that card, then deleted.')
      }
      existing = made.existing
      bot = made.bot
    } else if (fromTemplate) {
      bot = await createBotFromTemplate(botShareCreateDeps(runtime), { ...params, fromTemplate })
    } else {
      bot = await runtime.bots.create(params)
    }
    if (!existing && bot.projectId) {
      runtime.notifyMcpServersChanged?.()
    }
    // Ordinary bots wait for their owner. Takeover sends its own turn after the workspace moves.
    if (!bot.firstRun || params.takingOver || (existing && bot.surface !== 'tui')) {
      return { bot }
    }
    const text = params.handOff ? botMadeForWorkspacesKickoff(params.handOff) : botFirstKickoff(bot)
    if (bot.surface === 'tui') {
      // A repeat repairs a crash between saving the card and enqueueing its setup.
      await sendBotSetupHome(runtime, bot, text, fromOffer?.offerId ?? bot.id)
      return { bot }
    }
    const first = runtimeBotChats(runtime).sendToChat(bot.id, 'owner', text, 'bot-created')
    first.catch((error: unknown) => console.warn('[bots] first-run kickoff failed:', error))
    return { bot }
  }
})
