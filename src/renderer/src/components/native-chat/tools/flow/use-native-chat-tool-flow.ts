import { useShallow } from '@/store/shallow'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import {
  resolveNativeChatReasoningDisplay,
  resolveNativeChatToolFlowMode,
  resolveNativeChatToolFlowRecentCount,
  type NativeChatToolFlowMode
} from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { writeNativeChatAppearance } from '../../appearance/native-chat-appearance-write'

export type NativeChatToolFlowSettings = {
  toolFlowMode: NativeChatToolFlowMode
  toolFlowRecentCount: number
  hidesReasoning: boolean
}

export function useNativeChatToolFlow(): NativeChatToolFlowSettings {
  return useAppStoreKey(
    'settings',
    useShallow((settings) => ({
      toolFlowMode: resolveNativeChatToolFlowMode(settings?.nativeChatAppearance?.toolFlowMode),
      toolFlowRecentCount: resolveNativeChatToolFlowRecentCount(
        settings?.nativeChatAppearance?.toolFlowRecentCount
      ),
      hidesReasoning:
        resolveNativeChatReasoningDisplay(settings?.nativeChatReasoningDisplay) === 'hidden'
    }))
  )
}

export function setNativeChatToolFlowMode(toolFlowMode: NativeChatToolFlowMode): void {
  void writeNativeChatAppearance((current) => ({ ...current, toolFlowMode }))
}
