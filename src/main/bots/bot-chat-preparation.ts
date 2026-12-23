import type { Bot, BotAgent } from '../../shared/bot-types'
import { botHomeFolder } from './bot-home'
import { isReadOnlyRun, type BotBackgroundRuns } from './bot-background-run-records'
import { linkBotOwnSkills } from './bot-own-skills'
import { botSessionAgent } from './bot-preamble'
import { assertBotChatWritable, isBotHomeSwitching } from './bot-home-guard'
export async function prepareBotChat(
  bot: Bot,
  record: { sessionId: string; provider?: string },
  deps: {
    lookAround: BotBackgroundRuns
    isDispatchedWorker?: (sessionId: string) => boolean
    scrubToolSecrets?: (bot: Bot, agent?: BotAgent) => Promise<void>
  }
) {
  if (
    (bot.surface === 'tui' || isBotHomeSwitching(bot.id)) &&
    !deps.isDispatchedWorker?.(record.sessionId)
  ) {
    assertBotChatWritable(bot, isReadOnlyRun(deps.lookAround, record.sessionId))
  }
  const agent = botSessionAgent(bot.agent, record.provider)
  await deps.scrubToolSecrets?.(bot, agent)
  await linkBotOwnSkills(botHomeFolder(bot), { agent }).catch((error: unknown) => {
    console.warn("[bots] the bot's own skills could not be linked", bot.id, error)
  })
}
