import type { Translate } from '@/i18n/use-translate'
import {
  NATIVE_CHAT_TOOL_FLOW_MODES,
  type NativeChatToolFlowMode
} from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'

/** The header toggle's name for the current mode. */
export function nativeChatToolFlowStateLabel(
  mode: NativeChatToolFlowMode,
  recentCount: number,
  t: Translate
): string {
  switch (mode) {
    case 'expanded':
      return t('components.native-chat.toolFlow.stateExpanded', 'Tool flow: Expanded')
    case 'running':
      return t('components.native-chat.toolFlow.stateRunning', 'Tool flow: Running only')
    case 'recent':
      return t('components.native-chat.toolFlow.stateRecent', 'Tool flow: Recent ({{count}})', {
        count: recentCount
      })
    case 'compact':
      return t('components.native-chat.toolFlow.stateCollapsed', 'Tool flow: Collapsed')
  }
}

/** The modes as menu and select options. */
export function nativeChatToolFlowOptions(
  recentCount: number,
  t: Translate
): readonly { value: NativeChatToolFlowMode; label: string }[] {
  return NATIVE_CHAT_TOOL_FLOW_MODES.map((value) => ({
    value,
    label: optionLabel(value, recentCount, t)
  }))
}

function optionLabel(mode: NativeChatToolFlowMode, recentCount: number, t: Translate): string {
  switch (mode) {
    case 'expanded':
      return t('components.native-chat.toolFlow.optionAlwaysExpanded', 'Always expanded')
    case 'running':
      return t('components.native-chat.toolFlow.optionWhileRunning', 'Expanded while running')
    case 'recent':
      return t('components.native-chat.toolFlow.optionRecentCount', 'Recent {{count}}', {
        count: recentCount
      })
    case 'compact':
      return t('components.native-chat.toolFlow.optionAllCollapsed', 'All collapsed')
  }
}
