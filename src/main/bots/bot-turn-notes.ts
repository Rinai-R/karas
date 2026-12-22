// Scope items to the chat's person and identify the typist. Only owner chats hear owner questions.
import { withTimeout } from '../../shared/concurrency/promise-timeout-fallback'
import {
  type BotActiveWorkSection,
  botIdleItemsNote,
  type BotTurnNote,
  type BotTurnNoteRead
} from './bot-active-work'
import { lookAroundIdleItemFacts } from './bot-look-around-prompt'
import type { BotActiveWorkScope } from './bot-active-work-read'
import { botItemPeopleOfAudience, botItemsOfPeople } from './bot-item-access'
import { type BotTurnAudience, botTurnAskerLine, botTurnScope } from './bot-turn-audience'
import { botMessageTypist } from './bot-typed-in-orca'
import type { Bot, BotAgent } from '../../shared/bot-types'
import { BOT_WORK_NOTE_TIMEOUT_MS } from './bot-work-record'
import { botNeedsYouInChatNote } from './bot-unanswered-question-note'

export type BotTurnNoteSources = {
  audience: (sessionId: string) => BotTurnAudience
  /** The agent the chat runs on, which quotes others' words its own way; undefined when unknown. */
  agent: (botId: string, sessionId: string) => BotAgent | undefined
  activeWork: (
    botId: string,
    scope: BotActiveWorkScope,
    agent: BotAgent | undefined
  ) => Promise<BotActiveWorkSection>
  /** The agent, for who typed a turn's message (`botMessageTypist`). */
  bot: (botId: string) => Pick<Bot, 'shares'> | null
  /** Routes idle items to the chat they belong to; undefined while the chat records can't say. */
  routeIdleItems: (
    botId: string,
    sessionId: string,
    items: NonNullable<BotActiveWorkSection['idle']>
  ) => Parameters<typeof botIdleItemsNote>[3] | undefined
  /** Whether this turn is a registered Look-around opening message. */
  isLookOpening?: (botId: string, sessionId: string, clientMessageId: string) => boolean
}

export function createBotTurnNotes(sources: BotTurnNoteSources): BotTurnNoteRead {
  const idleSaid = new Map<string, Map<number, string>>()
  const needsYouSaid = new Map<string, string>()
  return async (sessionId, botId, message, clientMessageId) => {
    const audience = sources.audience(sessionId)
    const scope = botTurnScope(audience)
    const agent = sources.agent(botId, sessionId)
    const items = botItemsOfPeople(botItemPeopleOfAudience(audience))
    const work = await withTimeout<BotActiveWorkSection | undefined>(
      sources.activeWork(botId, { items, workers: scope.ownerWork }, agent),
      BOT_WORK_NOTE_TIMEOUT_MS,
      undefined
    )
    const needsYou =
      !message?.automationRun && work?.needsYou && scope.ownerAsks
        ? botNeedsYouInChatNote(needsYouSaid, sessionId, work.needsYou)
        : null
    const asker = botTurnAskerLine(
      audience,
      botMessageTypist(sources.bot(botId), message?.typedBy),
      agent
    )
    if (!work && !asker) {
      return null
    }
    let idle: BotTurnNote | null = null
    return {
      activeWork: work,
      get text() {
        try {
          if (work) {
            // Route empty results too, so the chat lineages drop what they watched.
            const candidates = work.idle ?? []
            const route = sources.routeIdleItems(botId, sessionId, candidates)
            idle = route ? botIdleItemsNote(idleSaid, sessionId, candidates, route) : null
          }
        } catch {
          idle = null
        }
        const lookFacts =
          work?.idleLookItems?.length &&
          clientMessageId &&
          sources.isLookOpening?.(botId, sessionId, clientMessageId)
            ? lookAroundIdleItemFacts(work.idleLookItems, agent)
            : null
        return [needsYou?.text, idle?.text, lookFacts, asker].filter(Boolean).join('\n\n')
      },
      given: () => {
        needsYou?.given()
        idle?.given()
      }
    }
  }
}
