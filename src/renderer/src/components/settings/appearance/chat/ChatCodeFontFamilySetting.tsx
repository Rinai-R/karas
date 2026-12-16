import { useState } from 'react'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import { resolveNativeChatAppearanceSettings } from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { useTranslate } from '@/i18n/use-translate'
import {
  NATIVE_CHAT_APPEARANCE_ROOT_CLASS,
  useNativeChatAppearanceStyle
} from '../../../native-chat/appearance/native-chat-appearance-style'
import { FontAutocomplete } from '../fonts/FontAutocomplete'
import { SettingsRow } from '../../form-controls/SettingsFormControls'
import { SettingsDisabledControlTooltip } from '../../form-controls/SettingsDisabledControlTooltip'
import { SearchableSetting } from '../../section-layout/SearchableSetting'
import {
  chatTerminalControlledHint,
  chatTerminalControlledTooltip,
  getChatAppearanceEntriesByKey
} from './chat-appearance-search'

const EMPTY_FONT_SUGGESTIONS: string[] = []

export function ChatCodeFontFamilySetting({
  settings,
  onChange,
  fontSuggestions = EMPTY_FONT_SUGGESTIONS,
  onRequestFontSuggestions,
  forceVisible
}: {
  settings: GlobalSettings
  onChange: (codeFontFamily: string) => void
  fontSuggestions?: string[]
  onRequestFontSuggestions?: () => void
  forceVisible?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const appearance = resolveNativeChatAppearanceSettings(settings.nativeChatAppearance)
  const matching = appearance.matchTerminalInterface
  const [previewFamily, setPreviewFamily] = useState<string | null>(null)
  const entry = getChatAppearanceEntriesByKey(undefined, t).codeFontFamily
  const style = useNativeChatAppearanceStyle({
    ...settings,
    nativeChatAppearance: {
      ...settings.nativeChatAppearance,
      codeFontFamily: previewFamily ?? appearance.codeFontFamily
    }
  })
  const defaultLabel = t('settings.appearance.chat.inheritCodeFont', 'Same as editor font')

  return (
    <SearchableSetting id={entry.targetSectionId} {...entry} forceVisible={forceVisible}>
      <SettingsRow
        label={entry.title}
        description={matching ? chatTerminalControlledHint(t) : entry.description}
        control={
          <SettingsDisabledControlTooltip
            reason={matching ? chatTerminalControlledTooltip(t) : undefined}
          >
            <FontAutocomplete
              value={appearance.codeFontFamily}
              ariaLabel={entry.title}
              suggestions={fontSuggestions}
              placeholder={defaultLabel}
              defaultOptionLabel={defaultLabel}
              disabled={matching}
              commitMode="blur"
              onChange={onChange}
              onRequestSuggestions={onRequestFontSuggestions}
              onPreviewFontFamily={setPreviewFamily}
            />
          </SettingsDisabledControlTooltip>
        }
      />
      <pre
        aria-label={t('settings.appearance.chat.codeFontPreviewLabel', 'Chat code font preview')}
        className={`${NATIVE_CHAT_APPEARANCE_ROOT_CLASS} mb-3 overflow-x-auto rounded-md border border-border px-3 py-2 font-mono text-chat-code leading-relaxed text-chat-foreground`}
        style={style}
      >
        <span className="italic text-chat-foreground-faint">
          // Maple Mono ligatures &amp; italic
        </span>
        {'\n'}
        {'if status == 401 && tok != "" { next := refresh() }'}
      </pre>
    </SearchableSetting>
  )
}
