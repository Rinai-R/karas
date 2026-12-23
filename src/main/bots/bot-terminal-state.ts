import type { Bot } from '../../shared/bot-types'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { botHomeInboxNeedsAttention } from './bot-home-inbox-state'
import { botTerminalFailed, getBotTerminal } from './bot-home-terminal'

export function botTerminalState(runtime: OrcaRuntimeService, bot: Bot) {
  const home = getBotTerminal(runtime, bot)
  const workspace = runtime.requireStore().getFolderWorkspace?.(bot.folderWorkspaceId)
  const row =
    home &&
    runtime
      .getAgentStatusRowsForPane(home.paneKey)
      .filter(
        (entry) =>
          entry.agentType === bot.agent &&
          !entry.restoredUnconfirmed &&
          (!entry.terminalHandle || entry.terminalHandle === home.handle)
      )
      .sort((a, b) => b.receivedAt - a.receivedAt)[0]
  const failed = botTerminalFailed(runtime, bot.id)
  const phase =
    failed || row?.state === 'blocked'
      ? 'blocked'
      : !home
        ? 'closed'
        : row?.state === 'working'
          ? 'busy'
          : row?.state === 'waiting'
            ? 'waiting'
            : row
              ? 'idle'
              : 'starting'
  return {
    phase,
    unread: workspace?.isUnread ? 1 : 0,
    needsYou:
      phase === 'blocked' || phase === 'waiting' || botHomeInboxNeedsAttention(runtime, bot.id),
    lastActivityAt: row?.receivedAt ?? workspace?.lastActivityAt ?? null,
    ...(failed ? { reason: 'bot_terminal_unavailable' } : {})
  }
}
