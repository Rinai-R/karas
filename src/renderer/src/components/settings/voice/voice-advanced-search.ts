import type { SettingsSearchEntry } from '../search/settings-search'
import { translate } from '@/i18n/i18n'
import { translateSearchKeyword } from '../search/settings-search-keywords'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { VOICE_SETTING_ANCHORS } from './voice-setting-anchors'

// The OpenAI key row shows only on the Cloud tab once a key is saved, so the result lands on the model card.
const getOpenaiTranscriptionSearchEntry = createLocalizedCatalog((): SettingsSearchEntry => ({
  targetSectionId: VOICE_SETTING_ANCHORS.speechModel,
  title: translate('auto.components.settings.voice.pane.search.ffaa3efe7c', 'OpenAI transcription'),
  description: translate(
    'auto.components.settings.voice.pane.search.dcc7846641',
    'Configure the OpenAI API key used for cloud speech-to-text models.'
  ),
  keywords: [
    ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
    ...translateSearchKeyword('auto.components.settings.voice.pane.search.3d8b853963', 'speech'),
    ...translateSearchKeyword('auto.components.settings.voice.pane.search.10d45a9fce', 'stt'),
    ...translateSearchKeyword('auto.components.settings.voice.pane.search.04c25a6fb0', 'openai'),
    ...translateSearchKeyword('auto.components.settings.voice.pane.search.2d206de105', 'api key'),
    ...translateSearchKeyword('auto.components.settings.voice.pane.search.f6e0dfa61c', 'cloud'),
    ...translateSearchKeyword(
      'auto.components.settings.voice.pane.search.322d457a0d',
      'transcription'
    )
  ]
}))

/** Rows inside the page's Advanced disclosure. */
export const getVoiceAdvancedSearchEntries = createLocalizedCatalog((): SettingsSearchEntry[] => [
  {
    title: translate('auto.components.settings.voice.pane.search.shortcutTitle', 'Shortcut'),
    description: translate(
      'auto.components.settings.voice.pane.search.shortcutDescription',
      'The key that starts dictation.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.shortcutKeyword',
        'keyboard'
      )
    ]
  },
  {
    title: translate('settings.pages.voice.testMicrophone', 'Test microphone'),
    keywords: translateSearchKeyword(
      'auto.components.settings.voice.pane.search.e360027a65',
      'microphone'
    )
  },
  {
    title: translate(
      'components.settings.voice.vocabulary.repoNameHint',
      'Use the repo name as a hint'
    ),
    description: translate(
      'components.settings.voice.vocabulary.repoNameHintDescription',
      "Helps recognize the repo's name."
    ),
    keywords: translateSearchKeyword(
      'auto.components.settings.voice.pane.search.089d31a45b',
      'dictation'
    )
  },
  {
    title: translate('components.settings.voice.cleanup.label', 'AI cleanup'),
    description: translate(
      'auto.components.settings.voice.pane.search.cleanupDescription',
      'Fix punctuation, numbers and spoken corrections with your agent before text lands.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.cleanupKeyword',
        'correction word'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.cleanupScratchKeyword',
        'scratch that'
      )
    ]
  },
  {
    title: translate(
      'auto.components.settings.voice.pane.search.silenceStopTitle',
      'Stop after silence'
    ),
    description: translate(
      'auto.components.settings.voice.pane.search.silenceStopDescription',
      'Choose how long dictation keeps listening when you stop talking.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.silenceStopKeyword',
        'silence'
      )
    ]
  },
  {
    title: translate(
      'auto.components.settings.voice.pane.search.keepLoadedTitle',
      'Keep model loaded'
    ),
    description: translate(
      'auto.components.settings.voice.pane.search.modelUnloadDescription',
      'Choose when the on-device speech model is unloaded from memory.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.080202facb', 'model'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.modelUnloadKeyword',
        'unload'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.modelMemoryKeyword',
        'memory'
      )
    ]
  },
  {
    title: translate('auto.components.settings.VoicePane.speechGpuLabel', 'Use GPU'),
    description: translate(
      'components.settings.voice.gpu.description',
      'Turn off if dictation freezes your computer.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.gpuKeyword',
        'graphics card'
      )
    ]
  },
  getOpenaiTranscriptionSearchEntry(),
  {
    targetSectionId: VOICE_SETTING_ANCHORS.speechModel,
    title: translate('settings.pages.voice.manageModels', 'Manage models'),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.080202facb', 'model'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.3d8b853963', 'speech'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.10d45a9fce', 'stt'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.b9dee49cd7',
        'download'
      ),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.04c25a6fb0', 'openai'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.2d206de105', 'api key'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.f6e0dfa61c', 'cloud')
    ]
  }
])
