import type { AutomationBotResultsTo } from '../../shared/automations/automation-definition'
import type { AutomationRun } from '../../shared/automations/history/automation-run'
import type { Bot } from '../../shared/bot-types'
import { LINEAR_ISSUE_KEY_PATTERN } from '../../shared/connector-bot-linear-contract'
import { opaqueSlackPlaceFromEvent } from '../../shared/connectors/slack-place'
import type { LinkableChat } from '../external-conversations/external-conversation-chat-delivery'
import type { ConversationKey } from '../external-conversations/external-conversation-types'
import type { BotRunThreads } from './bot-automation-launch'

export type ThreadRoute =
  | { kind: 'owner'; conversation: ConversationKey; chat: LinkableChat }
  | { kind: 'take' }
  | { kind: 'post'; conversation: ConversationKey }

export async function threadRoute(
  threads: BotRunThreads | undefined,
  run: Pick<AutomationRun, 'event' | 'trigger'>,
  runsIn: 'new' | 'chat'
): Promise<ThreadRoute> {
  const { event } = run
  if (run.trigger !== 'event' || !event?.conversation) {
    return { kind: 'take' }
  }
  // A Home answers many threads, so it never takes ownership of one.
  if (runsIn === 'chat') {
    return { kind: 'post', conversation: event.conversation }
  }
  const owner = event.threadOwner && (await threads?.ownerChat?.(event.threadOwner.conversation))
  if (!event.threadOwner || !owner) {
    return { kind: 'take' }
  }
  if (owner === 'gone') {
    threads?.release?.(event.threadOwner.conversation)
    return { kind: 'take' }
  }
  return { kind: 'owner', conversation: event.threadOwner.conversation, chat: owner }
}

/** Manual replays never post a result back to the original thread. */
export function threadResults(
  threads: BotRunThreads | undefined,
  run: Pick<AutomationRun, 'event' | 'trigger' | 'title'>,
  target: { workspaceId: string; bot: Pick<Bot, 'id' | 'agent'> },
  sessionId: string
): AutomationBotResultsTo {
  const { event } = run
  if (run.trigger === 'manual') {
    return 'none'
  }
  if (event?.source === 'linear' && event.subject && LINEAR_ISSUE_KEY_PATTERN.test(event.subject)) {
    return { linearIssue: event.subject }
  }
  const slackPlace = opaqueSlackPlaceFromEvent(event)
  const chat: LinkableChat = {
    worktreeId: target.workspaceId,
    sessionId,
    agent: target.bot.agent,
    bot: { kind: 'bot', botId: target.bot.id },
    ...(slackPlace ? { slackPlace } : {})
  }
  return event?.conversation && threads?.adopt(event.conversation, chat, run.title)
    ? 'thread'
    : 'none'
}
