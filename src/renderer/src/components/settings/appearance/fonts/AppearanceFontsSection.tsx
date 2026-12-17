import type React from 'react'
import { useState } from 'react'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import {
  normalizeNativeChatAppearanceSettings,
  resolveNativeChatAppearanceSettings
} from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import {
  explicitAppFontFamily,
  resolveGlobalFontFamily
} from '../../../../../../shared/app-lifecycle/appearance/font-inheritance'
import { DEFAULT_APP_FONT_FAMILY } from '../../../../../../shared/app-lifecycle/appearance/app-font-family'
import { useTranslate } from '@/i18n/use-translate'
import {
  NATIVE_CHAT_APPEARANCE_ROOT_CLASS,
  useNativeChatAppearanceStyle,
  usesNativeChatSystemFont
} from '../../../native-chat/appearance/native-chat-appearance-style'
import { writeNativeChatAppearance } from '../../../native-chat/appearance/native-chat-appearance-write'
import { FontAutocomplete } from './FontAutocomplete'
import { SettingsRow } from '../../form-controls/SettingsFormControls'
import { SettingsDisabledControlTooltip } from '../../form-controls/SettingsDisabledControlTooltip'
import { SearchableSetting } from '../../section-layout/SearchableSetting'
import {
  chatTerminalControlledHint,
  chatTerminalControlledTooltip
} from '../chat/chat-appearance-search'
import { getAppearanceFontEntriesByKey } from './appearance-fonts-search'

type AppearanceFontsSectionProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  fontSuggestions: string[]
  terminalFontSuggestions: string[]
  onRequestFontSuggestions?: () => void
  forceVisiblePrimary?: boolean
}

export function AppearanceFontsSection({
  settings,
  updateSettings,
  fontSuggestions,
  terminalFontSuggestions,
  onRequestFontSuggestions,
  forceVisiblePrimary = false
}: AppearanceFontsSectionProps): React.JSX.Element {
  const t = useTranslate()
  const entries = getAppearanceFontEntriesByKey()
  const appearance = resolveNativeChatAppearanceSettings(settings.nativeChatAppearance)
  const matching = appearance.matchTerminalInterface
  const hasGlobal = resolveGlobalFontFamily(settings) !== ''
  const [previewChat, setPreviewChat] = useState<string | null>(null)
  const [previewCode, setPreviewCode] = useState<string | null>(null)
  const previewStyle = useNativeChatAppearanceStyle({
    ...settings,
    nativeChatAppearance: {
      ...settings.nativeChatAppearance,
      fontFamily: previewChat ?? appearance.fontFamily,
      codeFontFamily: previewCode ?? appearance.codeFontFamily
    }
  })
  const sameAsGlobal = t('settings.appearance.fonts.sameAsGlobal', 'Same as global font')
  // Why: without a global font, an empty interface font shows the built-in default rather than an inherit option.
  const interfaceDefault = hasGlobal ? sameAsGlobal : undefined
  const chatDefault = hasGlobal
    ? sameAsGlobal
    : usesNativeChatSystemFont(settings)
      ? t('settings.appearance.chat.systemFont', 'System font')
      : t('settings.appearance.chat.inheritFont', 'Same as IDE font')
  const codeDefault = hasGlobal
    ? sameAsGlobal
    : t('settings.appearance.chat.inheritCodeFont', 'Same as chat font')
  const chatDisabledReason = matching ? chatTerminalControlledTooltip(t) : undefined
  const updateChat = (updates: { fontFamily?: string; codeFontFamily?: string }): void => {
    void writeNativeChatAppearance(
      (current) => normalizeNativeChatAppearanceSettings({ ...current, ...updates }),
      updateSettings
    )
  }

  return (
    <>
      <SearchableSetting
        id={entries.global.targetSectionId}
        {...entries.global}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={entries.global.title}
          description={entries.global.description}
          control={
            <FontAutocomplete
              value={settings.globalFontFamily ?? ''}
              ariaLabel={entries.global.title}
              suggestions={fontSuggestions}
              placeholder={t('settings.appearance.fonts.default', 'Default')}
              commitMode="blur"
              onRequestSuggestions={onRequestFontSuggestions}
              onChange={(globalFontFamily) => updateSettings({ globalFontFamily })}
            />
          }
        />
      </SearchableSetting>

      <SearchableSetting
        id={entries.interface.targetSectionId}
        {...entries.interface}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={entries.interface.title}
          description={entries.interface.description}
          control={
            <FontAutocomplete
              value={explicitAppFontFamily(settings)}
              ariaLabel={entries.interface.title}
              suggestions={fontSuggestions}
              placeholder={interfaceDefault ?? DEFAULT_APP_FONT_FAMILY}
              defaultOptionLabel={interfaceDefault}
              commitMode="blur"
              onRequestSuggestions={onRequestFontSuggestions}
              onChange={(appFontFamily) => updateSettings({ appFontFamily })}
            />
          }
        />
      </SearchableSetting>

      <SearchableSetting
        id={entries.chat.targetSectionId}
        {...entries.chat}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={entries.chat.title}
          description={matching ? chatTerminalControlledHint(t) : entries.chat.description}
          control={
            <SettingsDisabledControlTooltip reason={chatDisabledReason}>
              <FontAutocomplete
                value={appearance.fontFamily ?? ''}
                ariaLabel={entries.chat.title}
                suggestions={fontSuggestions}
                placeholder={chatDefault}
                defaultOptionLabel={chatDefault}
                disabled={matching}
                commitMode="blur"
                onRequestSuggestions={onRequestFontSuggestions}
                onPreviewFontFamily={setPreviewChat}
                onChange={(fontFamily) => updateChat({ fontFamily })}
              />
            </SettingsDisabledControlTooltip>
          }
        />
      </SearchableSetting>

      <SearchableSetting
        id={entries.code.targetSectionId}
        {...entries.code}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={entries.code.title}
          description={matching ? chatTerminalControlledHint(t) : entries.code.description}
          control={
            <SettingsDisabledControlTooltip reason={chatDisabledReason}>
              <FontAutocomplete
                value={appearance.codeFontFamily ?? ''}
                ariaLabel={entries.code.title}
                suggestions={terminalFontSuggestions}
                placeholder={codeDefault}
                defaultOptionLabel={codeDefault}
                disabled={matching}
                commitMode="blur"
                onRequestSuggestions={onRequestFontSuggestions}
                onPreviewFontFamily={setPreviewCode}
                onChange={(codeFontFamily) => updateChat({ codeFontFamily })}
              />
            </SettingsDisabledControlTooltip>
          }
        />
      </SearchableSetting>

      <SearchableSetting
        id={entries.terminal.targetSectionId}
        {...entries.terminal}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={entries.terminal.title}
          description={entries.terminal.description}
          control={
            <FontAutocomplete
              value={settings.terminalFontFamily}
              ariaLabel={entries.terminal.title}
              suggestions={terminalFontSuggestions}
              onRequestSuggestions={onRequestFontSuggestions}
              onChange={(terminalFontFamily) => updateSettings({ terminalFontFamily })}
            />
          }
        />
      </SearchableSetting>

      <SearchableSetting
        id={entries.editor.targetSectionId}
        {...entries.editor}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={entries.editor.title}
          description={entries.editor.description}
          control={
            <FontAutocomplete
              value={settings.editorFontFamily ?? ''}
              ariaLabel={entries.editor.title}
              suggestions={terminalFontSuggestions}
              placeholder={t(
                'auto.components.settings.EditorFontFamilySetting.placeholder',
                'Same as terminal font'
              )}
              onRequestSuggestions={onRequestFontSuggestions}
              onChange={(editorFontFamily) => updateSettings({ editorFontFamily })}
            />
          }
        />
      </SearchableSetting>

      <div
        aria-label={t('settings.appearance.fonts.previewLabel', 'Chat font preview')}
        className={`${NATIVE_CHAT_APPEARANCE_ROOT_CLASS} my-3 space-y-1.5 rounded-md border border-border px-3 py-2 text-chat-foreground`}
        style={previewStyle}
      >
        <p className="text-sm leading-(--chat-prose-line-height)">
          {t(
            'settings.appearance.chat.fontPreview',
            'The quick brown fox jumps over the lazy dog.'
          )}
        </p>
        <pre className="overflow-x-auto font-mono text-chat-code leading-relaxed">
          {'if status == 401 && token != "" { next := refresh() }'}
        </pre>
      </div>
    </>
  )
}
