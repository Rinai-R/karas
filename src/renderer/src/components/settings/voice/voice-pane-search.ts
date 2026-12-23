import type { SettingsSearchEntry } from '../search/settings-search'
import { translate } from '@/i18n/i18n'
import { translateSearchKeyword } from '../search/settings-search-keywords'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { getVoiceAdvancedSearchEntries } from './voice-advanced-search'
import { VOICE_SETTING_ANCHORS } from './voice-setting-anchors'

const getVoicePrimarySearchEntries = createLocalizedCatalog((): SettingsSearchEntry[] => [
  {
    title: translate('settings.pages.voice.enabled', 'Enable dictation'),
    description: translate(
      'auto.components.settings.voice.pane.search.698376a38d',
      'Master toggle for voice dictation features.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.3d8b853963', 'speech'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.e360027a65',
        'microphone'
      ),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.10d45a9fce', 'stt')
    ]
  },
  {
    targetSectionId: VOICE_SETTING_ANCHORS.mode,
    title: translate('settings.pages.voice.recordingMode', 'Recording mode'),
    description: translate(
      'auto.components.settings.voice.pane.search.748b33e531',
      'Toggle or hold-to-talk dictation behavior.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.d86f5600da', 'mode'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.6fa48bcd41', 'toggle'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.064a9bd94a', 'hold'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.931b1a9e53',
        'push to talk'
      )
    ]
  },
  {
    title: translate('auto.components.settings.voice.pane.search.microphoneTitle', 'Microphone'),
    description: translate(
      'auto.components.settings.voice.pane.search.microphoneDescription',
      'Choose which input device voice dictation uses.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.e360027a65',
        'microphone'
      ),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.micInput', 'input'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.micDevice', 'device'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.micAirpods', 'airpods'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.micDefault',
        'system default'
      )
    ]
  },
  {
    targetSectionId: VOICE_SETTING_ANCHORS.language,
    title: translate('auto.components.settings.voice.pane.search.9d83747eae', 'Dictation language'),
    description: translate(
      'auto.components.settings.voice.pane.search.dictationLanguageDescription',
      'Tell the speech model which language you speak.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.dictationLanguageKeyword',
        'language'
      ),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.10d45a9fce', 'stt')
    ]
  },
  {
    title: translate('settings.pages.voice.dictionary', 'Personal dictionary'),
    description: translate(
      'auto.components.settings.voice.pane.search.vocabularyDescription',
      'Names and code terms dictation spells your way, for you or for one repo.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.vocabularyKeyword',
        'dictionary'
      )
    ]
  },
  {
    title: translate(
      'auto.components.settings.voice.pane.search.c7a7eaa0da',
      'Remove filler words'
    ),
    description: translate(
      'auto.components.settings.voice.pane.search.fillerWordsDescription',
      'Drop “um”, “uh” and similar sounds from dictated text.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      ),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.fillerWordsKeyword',
        'filler words'
      )
    ]
  },
  {
    title: translate(
      'settings.pages.voice.confirmTerminalInsert',
      'Confirm before inserting into a terminal'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword(
        'auto.components.settings.voice.pane.search.089d31a45b',
        'dictation'
      )
    ]
  },
  {
    title: translate('settings.pages.voice.speechModel', 'Speech model'),
    description: translate(
      'auto.components.settings.voice.pane.search.56defcd6c3',
      'Select a local or cloud speech-to-text model to use for dictation.'
    ),
    keywords: [
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.7640ed9848', 'voice'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.080202facb', 'model'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.3d8b853963', 'speech'),
      ...translateSearchKeyword('auto.components.settings.voice.pane.search.10d45a9fce', 'stt')
    ]
  }
])

export function getVoicePaneSearchEntries(): SettingsSearchEntry[] {
  return [...getVoicePrimarySearchEntries(), ...getVoiceAdvancedSearchEntries()]
}
