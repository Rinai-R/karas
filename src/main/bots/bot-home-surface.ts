import type { Bot } from '../../shared/bot-types'
import { isOrcaSessionId } from '../../shared/agent-session/identity/orca-session-address'
import { resolveOrcaSessionParty } from '../runtime/orchestration/addressing/orchestration-party'
import { canonicalOrcaSessionId } from '../runtime/orchestration/addressing/session-lineage/canonical-orca-session-id'
import { folderWorkspaceKey } from '../../shared/workspace/identity/workspace-scope'
import { workspaceConversationKeys } from '../runtime/agent-session/records/agent-session-conversation-key-index'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { closeReplacedBotChat } from './bot-chat-replacement'
import { requireStructuredHost, runtimeBotChats } from './bot-chat-session'
import { admitBotHome } from './bot-home-guard'
import { noteBotHome } from './bot-home-inbox-state'
import { closeBotTerminal, openBotTerminal } from './bot-home-terminal'

const opening = new WeakMap<OrcaRuntimeService, Map<string, ReturnType<typeof openBotTerminal>>>()

export function ensureBotHome(
  runtime: OrcaRuntimeService,
  botId: string,
  openChat: () => Promise<string> = () => runtimeBotChats(runtime).ensure(botId, 'owner')
) {
  return admitBotHome(botId, async () => {
    runtime.bots.assertEnabled()
    const bot = runtime.bots.list().find((entry) => entry.id === botId)
    if (!bot) {
      throw new Error('bot_not_found')
    }
    if (bot.surface !== 'tui') {
      const sessionId = await openChat()
      const generation = bot.generation ?? 0
      // Only a Bot that changed surface can still be owed reports by a terminal's Workers.
      if (generation > 0 && isOrcaSessionId(sessionId)) {
        noteBotHome(runtime, botId, canonicalOrcaSessionId(sessionId))
      }
      return { surface: 'chat' as const, sessionId, generation }
    }
    const starts = opening.get(runtime) ?? new Map<string, ReturnType<typeof openBotTerminal>>()
    const current = starts.get(botId)
    if (current) {
      return current
    }
    opening.set(runtime, starts)
    const start = openBotTerminal(runtime, bot)
    starts.set(botId, start)
    try {
      const home = await start
      noteBotHome(runtime, botId, home.paneKey)
      return home
    } finally {
      starts.delete(botId)
    }
  })
}

export async function retireBotHome(runtime: OrcaRuntimeService, bot: Bot): Promise<void> {
  if (bot.surface === 'tui') {
    await closeBotTerminal(runtime, bot)
    return
  }
  const { store } = (await requireStructuredHost(runtime)).deps
  const home = folderWorkspaceKey(bot.folderWorkspaceId)
  const records = store.conversationsKeyedBy(workspaceConversationKeys, home)
  for (const record of records) {
    if (
      isOrcaSessionId(record.sessionId) &&
      resolveOrcaSessionParty(record.sessionId, runtime.getOrchestrationDb()).terminalHandle !==
        null
    ) {
      continue
    }
    const result = await closeReplacedBotChat(runtime, record.sessionId)
    if (!result.stopped) {
      throw new Error(result.reason ?? 'Bot chat is still running.')
    }
  }
}
