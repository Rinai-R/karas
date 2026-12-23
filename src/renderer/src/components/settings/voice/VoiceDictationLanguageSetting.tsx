import type { SpeechModelManifest, VoiceSettings } from '../../../../../shared/speech/speech-types'
import {
  DICTATION_LANGUAGE_AUTO,
  DICTATION_LANGUAGES,
  engineDictationLanguage
} from '../../../../../shared/speech/models/dictation-language'
import { translate } from '@/i18n/i18n'
import { useIntlLocale, useTranslate, type Translate } from '@/i18n/use-translate'
import { languageDisplayName, uiCollator } from '@/i18n/ui-intl-formatters'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { SettingsSearchableSelect } from '../form-controls/SettingsSearchableSelect'
import { speechModelLabel } from './speech-model-label'
import { VOICE_SETTING_ANCHORS } from './voice-setting-anchors'

// Intl formatter caches key on option identity, so this must be a module constant.
const NAME_COLLATOR: Intl.CollatorOptions = { sensitivity: 'base' }

/** How the selected model limits the choice; nothing when it simply follows it. */
function describeLanguageSetting(
  model: SpeechModelManifest | undefined,
  language: string,
  modelIgnoresLanguage: boolean,
  t: Translate = translate,
  intlLocale?: string
): string | undefined {
  if (model && modelIgnoresLanguage) {
    const label = speechModelLabel(model, t)
    // Models without a language hint either know one language or work out which of theirs you speak.
    return model.languages.length === 1
      ? t(
          'components.settings.voice.dictationLanguage.alwaysUses',
          'The language you speak. {{model}} always uses {{language}}.',
          { model: label, language: languageDisplayName(model.languages[0], intlLocale) }
        )
      : t(
          'components.settings.voice.dictationLanguage.detectsItself',
          'The language you speak. {{model}} detects it by itself.',
          { model: label }
        )
  }
  if (model && language !== DICTATION_LANGUAGE_AUTO && !engineDictationLanguage(model, language)) {
    return t(
      'components.settings.voice.dictationLanguage.unsupported',
      "{{model}} doesn't support {{language}}, so it detects the language itself.",
      { model: speechModelLabel(model, t), language: languageDisplayName(language, intlLocale) }
    )
  }
  return undefined
}

type VoiceDictationLanguageSettingProps = {
  voiceSettings: VoiceSettings
  selectedModel: SpeechModelManifest | undefined
  onUpdateVoiceSettings: (updates: Partial<VoiceSettings>) => void
}

export function VoiceDictationLanguageSetting({
  voiceSettings,
  selectedModel,
  onUpdateVoiceSettings
}: VoiceDictationLanguageSettingProps): React.JSX.Element {
  const t = useTranslate()
  const intlLocale = useIntlLocale()
  const modelIgnoresLanguage = selectedModel !== undefined && !selectedModel.dictationLanguages
  const language = voiceSettings.dictationLanguage || DICTATION_LANGUAGE_AUTO
  // Every language, even ones this model lacks: the choice also rates the other models.
  const codes = [
    ...new Set([
      ...(language === DICTATION_LANGUAGE_AUTO ? [] : [language]),
      ...DICTATION_LANGUAGES,
      ...(selectedModel?.dictationLanguages ?? [])
    ])
  ]
  const collator = uiCollator(NAME_COLLATOR, intlLocale)
  const options = codes
    .map((code) => ({ code, name: languageDisplayName(code, intlLocale) }))
    .sort((a, b) => collator.compare(a.name, b.name))
  const label = t('auto.components.settings.voice.pane.search.9d83747eae', 'Dictation language')
  const autoLabel = t('settings.pages.voice.detectLanguage', 'Detect automatically')

  return (
    <SettingsRow
      id={VOICE_SETTING_ANCHORS.language}
      label={label}
      description={describeLanguageSetting(
        selectedModel,
        language,
        modelIgnoresLanguage,
        t,
        intlLocale
      )}
      control={
        <SettingsSearchableSelect
          ariaLabel={label}
          compact
          disabled={!voiceSettings.enabled}
          value={language}
          groups={[
            {
              key: 'dictation-languages',
              options: [
                { value: DICTATION_LANGUAGE_AUTO, label: autoLabel },
                ...options.map(({ code, name }) => ({
                  value: code,
                  label: name,
                  keywords: [code]
                }))
              ]
            }
          ]}
          searchPlaceholder={t(
            'auto.components.settings.SettingsSearchableSelect.searchLanguages',
            'Search languages…'
          )}
          onValueChange={(value) => onUpdateVoiceSettings({ dictationLanguage: value })}
        />
      }
    />
  )
}
