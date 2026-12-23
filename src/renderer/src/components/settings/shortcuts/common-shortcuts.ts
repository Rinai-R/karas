import type { KeybindingActionId } from '../../../../../shared/keybindings/types'
import { translate } from '@/i18n/i18n'
import { translateShortcutGroupTitle } from './shortcut-action-copy'

/** Short names the page gives its common rows; the full list and conflicts use the action's own title. */
const COMMON_SHORTCUT_LABELS = new Map<KeybindingActionId, () => string>([
  ['tab.newAgent', () => translate('settings.pages.shortcuts.newChat', 'New chat')],
  ['worktree.palette', () => translate('settings.pages.shortcuts.quickSearch', 'Quick search')],
  ['tab.newTerminal', () => translate('settings.pages.shortcuts.newTerminal', 'New terminal')],
  ['tab.close', () => translate('settings.pages.shortcuts.closeTab', 'Close tab')]
])

export function getCommonShortcutLabel(actionId: KeybindingActionId): string | undefined {
  return COMMON_SHORTCUT_LABELS.get(actionId)?.()
}

export const COMMON_SHORTCUT_GROUPS: readonly {
  id: string
  title: () => string
  actionIds: readonly KeybindingActionId[]
}[] = [
  {
    id: 'frequent',
    title: () => translate('settings.pages.shortcuts.frequentGroup', 'Frequently used'),
    actionIds: [
      'tab.newAgent',
      'worktree.palette',
      'worktree.quickOpen',
      'sidebar.left.toggle',
      'app.settings'
    ]
  },
  {
    id: 'terminal-tabs',
    title: () => translate('settings.pages.shortcuts.terminalTabsGroup', 'Terminal & tabs'),
    actionIds: ['tab.newTerminal', 'tab.newBrowser', 'tab.close', 'tab.reopenClosed']
  },
  {
    id: 'panes',
    title: () => translateShortcutGroupTitle('Terminal Panes'),
    actionIds: ['terminal.splitRight', 'terminal.splitDown', 'terminal.search']
  },
  {
    id: 'chat',
    title: () => translateShortcutGroupTitle('Chat'),
    actionIds: ['chat.find', 'chat.sideChat']
  }
]
