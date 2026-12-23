import type {
  SpeechModelManifest,
  SpeechModelState,
  VoiceSettings
} from '../../../../../shared/speech/speech-types'
import {
  dictationShortcutMode,
  dictationShortcutModeSettings,
  type DictationShortcutMode
} from '../../../../../shared/speech/dictation/dictation-shortcut-mode'
import { useTranslate, type Translate } from '@/i18n/use-translate'
import { Switch } from '../../ui/switch'
import { SettingsRow, SettingsSegmentedControl } from '../form-controls/SettingsFormControls'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { isSpeechModelDownloading } from './voice-speech-model-rows'
import { speechModelLabel } from './speech-model-label'
import { VoiceMicrophoneSetting } from './VoiceMicrophoneSetting'
import { VOICE_SETTING_ANCHORS } from './voice-setting-anchors'

type VoiceDictationSettingsProps = {
  voiceSettings: VoiceSettings
  /** False until main sends the catalog; the status waits so it never claims there is no model. */
  catalogLoaded: boolean
  selectedModel: SpeechModelManifest | undefined
  selectedState: SpeechModelState | undefined
  permissionPending: boolean
  onToggleVoiceDictation: () => void
  onUpdateVoiceSettings: (updates: Partial<VoiceSettings>) => void
}

/** What stops dictation from working yet, or what it does once a model is ready. */
function dictationDescription(
  { catalogLoaded, selectedModel, selectedState }: VoiceDictationSettingsProps,
  t: Translate
): string {
  const model = selectedModel ? speechModelLabel(selectedModel, t) : ''
  if (selectedModel && selectedState?.needsUpdate) {
    return t(
      'components.settings.voice.dictation.needsUpdate',
      'Update {{model}} below to keep dictating.',
      { model }
    )
  }
  if (isSpeechModelDownloading(selectedState)) {
    return t(
      'components.settings.voice.dictation.downloading',
      'Works once {{model}} finishes downloading.',
      { model }
    )
  }
  if (catalogLoaded && (!selectedModel || selectedState?.status !== 'ready')) {
    return t(
      'components.settings.voice.dictation.noModel',
      'Download a speech model below to start. It runs on this computer, so your audio stays here.'
    )
  }
  return t(
    'settings.pages.voice.enabledDescription',
    'Turn speech into text in the active input field.'
  )
}

export function VoiceDictationSettings(props: VoiceDictationSettingsProps): React.JSX.Element {
  const { voiceSettings, permissionPending, onToggleVoiceDictation, onUpdateVoiceSettings } = props
  const t = useTranslate()
  const enabledLabel = t('settings.pages.voice.enabled', 'Enable dictation')
  const modeLabel = t('settings.pages.voice.recordingMode', 'Recording mode')
  const disabled = !voiceSettings.enabled

  return (
    <SettingsGroup title={t('settings.pages.voice.inputGroup', 'Voice input')}>
      <SettingsRow
        setting="voice"
        label={enabledLabel}
        description={dictationDescription(props, t)}
        control={
          <Switch
            checked={voiceSettings.enabled}
            aria-label={enabledLabel}
            aria-busy={permissionPending}
            disabled={permissionPending}
            onCheckedChange={onToggleVoiceDictation}
            className="disabled:cursor-wait disabled:opacity-70"
          />
        }
      />
      <VoiceMicrophoneSetting
        voiceSettings={voiceSettings}
        onUpdateVoiceSettings={onUpdateVoiceSettings}
      />
      <SettingsRow
        id={VOICE_SETTING_ANCHORS.mode}
        label={modeLabel}
        control={
          <SettingsSegmentedControl<DictationShortcutMode>
            value={dictationShortcutMode(voiceSettings)}
            onChange={(next) => onUpdateVoiceSettings(dictationShortcutModeSettings(next))}
            ariaLabel={modeLabel}
            options={[
              {
                value: 'hold',
                label: t('settings.pages.voice.holdToTalk', 'Hold to talk'),
                disabled
              },
              {
                value: 'toggle',
                label: t('settings.pages.voice.toggleRecording', 'Toggle'),
                disabled
              },
              {
                value: 'auto',
                label: t('auto.components.settings.VoicePane.dictationModeAuto', 'Auto'),
                disabled
              }
            ]}
          />
        }
      />
    </SettingsGroup>
  )
}
