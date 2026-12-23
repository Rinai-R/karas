import { useId } from 'react'
import { useTranslate } from '@/i18n/use-translate'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../ui/select'
import { SettingsRow } from '../../settings/form-controls/SettingsFormControls'
import {
  NATIVE_CHAT_TOOL_FLOW_MODES,
  resolveNativeChatAppearanceSettings,
  type NativeChatAppearanceSettings
} from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { nativeChatToolFlowOptions } from '../tools/flow/native-chat-tool-flow-labels'

/** Which tool cards start open. */
export function NativeChatToolFlowSettingRow({
  settings,
  update
}: {
  settings: GlobalSettings
  update: (updates: NativeChatAppearanceSettings) => void
}): React.JSX.Element {
  const t = useTranslate()
  const labelId = useId()
  const { toolFlowMode, toolFlowRecentCount } = resolveNativeChatAppearanceSettings(
    settings.nativeChatAppearance
  )
  return (
    <SettingsRow
      label={t('settings.appearance.chat.toolFlow', 'Tool calls')}
      labelId={labelId}
      control={
        <Select
          value={toolFlowMode}
          onValueChange={(value) => {
            const mode = NATIVE_CHAT_TOOL_FLOW_MODES.find((option) => option === value)
            if (mode) {
              update({ toolFlowMode: mode })
            }
          }}
        >
          <SelectTrigger aria-labelledby={labelId}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent align="end">
            {nativeChatToolFlowOptions(toolFlowRecentCount, t).map((option) => (
              <SelectItem key={option.value} value={option.value}>
                {option.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      }
    />
  )
}
