import type { Bot } from '../../../../shared/bot-types'
import type { WorktreeStatus } from '../../../../shared/worktree/row-display/worktree-status-rollup'
import type { Translate } from '@/i18n/use-translate'
import type { BotRowLine } from './bot-row-activity-line'

type Home = Pick<Bot, 'surface' | 'homeState' | 'shareViewer'>

function terminalState(bot: Home) {
  return bot.surface === 'tui' && !bot.shareViewer ? bot.homeState : undefined
}

export function terminalHomeActivity(bot: Home | null): 'waiting' | 'working' | null {
  const state = bot && terminalState(bot)
  if (state?.needsYou || state?.phase === 'waiting' || state?.phase === 'blocked') {
    return 'waiting'
  }
  return state?.phase === 'busy' ? 'working' : null
}

export function botHomeActivity(bot: Home, fallback: WorktreeStatus): WorktreeStatus {
  const activity = terminalHomeActivity(bot)
  if (activity === 'waiting' || fallback === 'permission') {
    return 'permission'
  }
  return activity ?? fallback
}

export function botHomeUnread(bot: Home, folderUnread: boolean): boolean {
  const state = terminalState(bot)
  return state ? state.unread > 0 : folderUnread
}

export function terminalHomeDetail(bot: Home, t: Translate): string {
  const state = terminalState(bot)
  if (state?.phase === 'blocked' || state?.reason === 'bot_terminal_unavailable') {
    return t(
      'bots.surface.failed',
      'Could not open Home. Check the host connection and permissions, then try again.'
    )
  }
  return state?.phase === 'waiting'
    ? t('bots.needs.waiting', 'Waiting for you')
    : t('bots.surface.attention', 'Terminal needs your attention.')
}

export function terminalHomeLine(bot: Bot, t: Translate): BotRowLine | null {
  const state = terminalState(bot)
  if (!state || bot.paused) {
    return null
  }
  const activity = terminalHomeActivity(bot)
  if (!activity) {
    return null
  }
  return {
    kind: 'activity',
    place: null,
    text:
      activity === 'waiting'
        ? terminalHomeDetail(bot, t)
        : t('bots.surface.busy', 'The agent is working.'),
    at: state.lastActivityAt
  }
}
