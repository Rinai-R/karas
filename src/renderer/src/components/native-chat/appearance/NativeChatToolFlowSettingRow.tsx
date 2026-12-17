import { useId } from 'react'
import { useTranslate } from '@/i18n/use-translate'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../ui/select'
import { NumberField, SettingsRow } from '../../settings/form-controls/SettingsFormControls'
import {
  DEFAULT_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT,
  MAX_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT,
  MIN_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT,
  NATIVE_CHAT_TOOL_FLOW_MODES,
  resolveNativeChatAppearanceSettings,
  type NativeChatAppearanceSettings
} from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { nativeChatToolFlowOptions } from '../tools/flow/native-chat-tool-flow-labels'

/** Which tool cards start open, and how many recent calls stay open. */
export function NativeChatToolFlowSettingRow({
  settings,
  update
}: {
  settings: GlobalSettings
  update: (updates: NativeChatAppearanceSettings) => void
}): React.JSX.Element {
  const t = useTranslate()
  const labelId = useId()
  const descriptionId = useId()
  const { toolFlowMode, toolFlowRecentCount } = resolveNativeChatAppearanceSettings(
    settings.nativeChatAppearance
  )
  return (
    <>
      <SettingsRow
        label={t('settings.appearance.chat.toolFlow', 'Tool calls')}
        labelId={labelId}
        description={t(
          'settings.appearance.chat.toolFlowDescription',
          'Which tool call cards start open in the transcript.'
        )}
        descriptionId={descriptionId}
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
            <SelectTrigger
              aria-labelledby={labelId}
              aria-describedby={descriptionId}
              className="min-w-40 max-w-full"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {nativeChatToolFlowOptions(toolFlowRecentCount, t).map((option) => (
                <SelectItem key={option.value} value={option.value}>
                  {option.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        }
      />
      {toolFlowMode === 'recent' ? (
        <NumberField
          label={t('settings.appearance.chat.toolFlowRecentCount', 'Open recent calls')}
          description={t(
            'settings.appearance.chat.toolFlowRecentCountDescription',
            'How many of the latest tool calls stay open while a reply runs. They fold when it finishes.'
          )}
          value={toolFlowRecentCount}
          defaultValue={DEFAULT_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT}
          min={MIN_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT}
          max={MAX_NATIVE_CHAT_TOOL_FLOW_RECENT_COUNT}
          integer
          onChange={(count) => update({ toolFlowRecentCount: count })}
        />
      ) : null}
    </>
  )
}
