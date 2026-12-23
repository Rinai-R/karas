import type { SpeechModelManifest, VoiceSettings } from '../../../../../shared/speech/speech-types'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { useTranslate } from '@/i18n/use-translate'
import { Button } from '../../ui/button'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { speechModelLabel } from './speech-model-label'
import { useVoiceMicrophoneTest } from './use-voice-microphone-test'
import { microphoneAccessErrorMessage } from './voice-microphone-error'
import { VoiceMicrophoneTestPanel } from './VoiceMicrophoneTestPanel'

export function VoiceMicrophoneTestSetting({
  voiceSettings,
  readyModel
}: {
  voiceSettings: VoiceSettings
  /** The selected model when it is ready, so the test can show what it heard. */
  readyModel: SpeechModelManifest | undefined
}): React.JSX.Element {
  const t = useTranslate()
  const test = useVoiceMicrophoneTest(voiceSettings, readyModel)
  // Keeps the test's model load and microphone from competing with a live dictation.
  const dictationActive = useAppStoreKey(
    'dictationState',
    (dictationState) => dictationState !== 'idle'
  )
  const testBusy = ['starting', 'recording', 'playing'].includes(test.phase.kind)
  const showsPanel = test.phase.kind !== 'idle' && test.phase.kind !== 'starting'
  return (
    <div data-settings-row="" className={showsPanel ? 'space-y-2 pb-3' : undefined}>
      <SettingsRow
        label={t('settings.pages.voice.testMicrophone', 'Test microphone')}
        control={
          <Button
            variant="outline"
            size="sm"
            disabled={testBusy || dictationActive}
            onClick={() => void test.start()}
          >
            {t('components.settings.voice.micTest.test', 'Test')}
          </Button>
        }
      />
      <VoiceMicrophoneTestPanel
        phase={test.phase}
        heard={test.heard}
        level={test.meter.level}
        modelLabel={readyModel ? speechModelLabel(readyModel, t) : undefined}
        microphoneError={microphoneAccessErrorMessage}
        onStop={test.stopRecording}
        onSkip={test.skipPlayback}
        onPlayAgain={test.play}
        onTestAgain={() => void test.start()}
      />
    </div>
  )
}
