import type { BotHomeState } from '../../../src/shared/bot-types'
import { foldBotStatus, type BotRowStatus } from '../../../src/shared/bots/bot-row-status'
import type { RuntimeWorktreeAgentRow } from '../../../src/shared/worktree/catalog/runtime-worktree-contracts'
import { agentStatusGroup } from '../agents/agent-list-rows'
import type { Translate } from '../i18n/mobile-i18n'
import { agentDotState } from '../worktree/agent-lineage/agent-row-display'

export function chatHomeDot(
  rows: readonly RuntimeWorktreeAgentRow[],
  paused: boolean,
  now: number
): BotRowStatus {
  let working = false
  for (const agent of rows) {
    const group = agentStatusGroup(agentDotState(agent, now))
    if (group === 'needs-you') {
      return 'permission'
    }
    working ||= group === 'working'
  }
  return foldBotStatus(working ? 'working' : 'inactive', paused)
}

export function terminalNeedsYou(state: BotHomeState | undefined): boolean {
  return state?.needsYou === true || state?.phase === 'blocked' || state?.phase === 'waiting'
}

/** A terminal Home is also a worktree agent row. Use its host state once, including on relays. */
export function terminalHomeStatus(
  state: BotHomeState | undefined,
  paused: boolean,
  t: Translate
): { status: BotRowStatus; line: string } {
  const terminal = t('session.sheets.terminal', 'Terminal')
  if (paused) {
    return { status: 'inactive', line: t('bots.row.paused', 'Paused') }
  }
  if (terminalNeedsYou(state)) {
    const message =
      state?.reason === 'bot_terminal_unavailable'
        ? t('session.agentLaunch.startFailed', "Couldn't start the agent.")
        : state?.phase === 'waiting'
          ? t('worktree.agentRowDisplay.waiting', 'Waiting for input')
          : t('bots.chats.needsYou', 'Needs you')
    return { status: 'permission', line: `${terminal} · ${message}` }
  }
  switch (state?.phase ?? 'closed') {
    case 'busy':
      return {
        status: 'working',
        line: `${terminal} · ${t('sidebar.cardSlot.working', 'Working')}`
      }
    case 'starting':
    case 'restoring':
      return { status: 'working', line: `${terminal} · ${t('bots.groups.starting', 'Starting…')}` }
    case 'switching':
      return {
        status: 'working',
        line: `${terminal} · ${t('bots.surface.switching', 'Switching…')}`
      }
    case 'idle':
      return { status: 'active', line: `${terminal} · ${t('bots.row.idle', 'Idle')}` }
    default:
      return { status: 'inactive', line: terminal }
  }
}
