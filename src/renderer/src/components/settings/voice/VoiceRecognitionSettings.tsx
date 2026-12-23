import { useId } from 'react'
import type {
  SpeechModelManifest,
  SpeechModelState,
  VoiceSettings
} from '../../../../../shared/speech/speech-types'
import { useTranslate } from '@/i18n/use-translate'
import { appStoreActions } from '@/store/actions'
import { Button } from '../../ui/button'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectSeparator,
  SelectTrigger,
  SelectValue
} from '../../ui/select'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { speechModelLabel } from './speech-model-label'
import { VoiceDictationLanguageSetting } from './VoiceDictationLanguageSetting'
import { VoiceDictionarySetting } from './VoiceDictionarySetting'
import { VOICE_SETTING_ANCHORS } from './voice-setting-anchors'

const MANAGE_MODELS_VALUE = 'manage-models'

type VoiceRecognitionSettingsProps = {
  voiceSettings: VoiceSettings
  /** null until main sends it. */
  catalog: SpeechModelManifest[] | null
  modelStates: readonly SpeechModelState[]
  selectedModel: SpeechModelManifest | undefined
  /** The model to download while dictation has none to use. */
  setUpModel: SpeechModelManifest | undefined
  setUpPending: boolean
  onSetUp: () => void
  onUpdateVoiceSettings: (updates: Partial<VoiceSettings>) => void
}

export function VoiceRecognitionSettings({
  voiceSettings,
  catalog,
  modelStates,
  selectedModel,
  setUpModel,
  setUpPending,
  onSetUp,
  onUpdateVoiceSettings
}: VoiceRecognitionSettingsProps): React.JSX.Element {
  const t = useTranslate()
  const modelLabelId = useId()
  const readyIds = new Set(
    modelStates.filter((state) => state.status === 'ready').map((state) => state.id)
  )
  const models = (catalog ?? []).filter(
    (model) => readyIds.has(model.id) || model.id === selectedModel?.id
  )

  return (
    <SettingsGroup title={t('settings.pages.voice.recognitionGroup', 'Speech recognition')}>
      <SettingsRow
        labelId={modelLabelId}
        label={t('settings.pages.voice.speechModel', 'Speech model')}
        description={
          selectedModel && selectedModel.provider !== 'local'
            ? t('settings.pages.voice.cloudAudio', 'Audio is sent to the cloud provider.')
            : t('settings.pages.voice.localAudio', 'Audio stays on this computer.')
        }
        control={
          setUpModel && !models.some((model) => readyIds.has(model.id)) ? (
            <div className="flex items-center gap-2.5">
              <span className="text-xs text-muted-foreground">
                {speechModelLabel(setUpModel, t)}
              </span>
              <Button size="sm" disabled={setUpPending} onClick={onSetUp}>
                {t('components.settings.voice.models.download', 'Download')}
              </Button>
            </div>
          ) : (
            <Select
              value={selectedModel?.id ?? ''}
              disabled={!voiceSettings.enabled || catalog === null}
              onValueChange={(value) => {
                if (value === MANAGE_MODELS_VALUE) {
                  appStoreActions.openSettingsTarget({
                    pane: 'voice',
                    repoId: null,
                    sectionId: VOICE_SETTING_ANCHORS.speechModel
                  })
                } else {
                  onUpdateVoiceSettings({ sttModel: value })
                }
              }}
            >
              <SelectTrigger size="sm" aria-labelledby={modelLabelId}>
                <SelectValue
                  placeholder={t('settings.pages.voice.chooseModel', 'Choose a model')}
                />
              </SelectTrigger>
              <SelectContent align="end">
                {models.map((model) => (
                  <SelectItem key={model.id} value={model.id}>
                    {speechModelLabel(model, t)}
                  </SelectItem>
                ))}
                <SelectSeparator />
                <SelectItem value={MANAGE_MODELS_VALUE}>
                  {t('settings.pages.voice.manageModels', 'Manage models')}
                </SelectItem>
              </SelectContent>
            </Select>
          )
        }
      />
      <VoiceDictationLanguageSetting
        voiceSettings={voiceSettings}
        selectedModel={selectedModel}
        onUpdateVoiceSettings={onUpdateVoiceSettings}
      />
      <VoiceDictionarySetting
        voiceSettings={voiceSettings}
        onUpdateVoiceSettings={onUpdateVoiceSettings}
      />
    </SettingsGroup>
  )
}
