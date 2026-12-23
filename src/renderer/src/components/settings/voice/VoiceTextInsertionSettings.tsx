import type { VoiceSettings } from '../../../../../shared/speech/speech-types'
import { useTranslate } from '@/i18n/use-translate'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { SettingsGroup } from '../section-layout/SettingsGroup'

export function VoiceTextInsertionSettings({
  voiceSettings,
  onUpdateVoiceSettings
}: {
  voiceSettings: VoiceSettings
  onUpdateVoiceSettings: (updates: Partial<VoiceSettings>) => void
}): React.JSX.Element {
  const t = useTranslate()
  return (
    <SettingsGroup title={t('settings.pages.voice.insertionGroup', 'Text insertion')}>
      <SettingsSwitchRow
        label={t('components.settings.voice.fillerWords.0134406785', 'Remove filler words')}
        checked={voiceSettings.removeFillerWords}
        disabled={!voiceSettings.enabled}
        onChange={(removeFillerWords) => onUpdateVoiceSettings({ removeFillerWords })}
      />
      <SettingsSwitchRow
        label={t(
          'settings.pages.voice.confirmTerminalInsert',
          'Confirm before inserting into a terminal'
        )}
        checked={voiceSettings.terminalConfirmBeforeInsert}
        disabled={!voiceSettings.enabled}
        onChange={(terminalConfirmBeforeInsert) =>
          onUpdateVoiceSettings({ terminalConfirmBeforeInsert })
        }
      />
    </SettingsGroup>
  )
}
