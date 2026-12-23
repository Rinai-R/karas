import type React from 'react'
import { useState } from 'react'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import { resolveNativeChatAppearanceSettings } from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import {
  explicitAppFontFamily,
  resolveGlobalFontFamily
} from '../../../../../../shared/app-lifecycle/appearance/font-inheritance'
import { defaultTerminalFontFamily } from '../../../../../../shared/terminal/appearance/terminal-platform-defaults'
import { getRendererAppPlatform } from '@/app-shell/platform/renderer-app-platform'
import { useConfirmationDialog } from '@/components/dismiss/confirmation/confirmation-dialog-context'
import { Button } from '@/components/ui/button'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../../search/settings-search'
import { SettingsGroup } from '../../section-layout/SettingsGroup'
import {
  getAppearanceFontAreaEntries,
  getAppearanceFontEntriesByKey,
  getAppearanceFontsTitle,
  type FontArea
} from './appearance-fonts-search'
import { ChatFontRows } from './ChatFontRows'
import { EditorFontRows } from './EditorFontRows'
import { FontAreaDisclosure } from './FontAreaDisclosure'
import { InterfaceFontRows } from './InterfaceFontRows'
import { resetTypography } from './reset-typography'
import { TerminalFontRows } from './TerminalFontRows'
import { FontPickerRow, type FontPickerSource } from './TypographyRows'

export function AppearanceFontsSection({
  settings,
  updateSettings,
  fontSuggestions,
  onRequestFontSuggestions
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  fontSuggestions: string[]
  onRequestFontSuggestions?: () => void
}): React.JSX.Element | null {
  const t = useTranslate()
  const confirm = useConfirmationDialog()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const [openArea, setOpenArea] = useState<FontArea | null>(null)

  const title = getAppearanceFontsTitle(t)
  const entries = getAppearanceFontEntriesByKey(t)
  const areaEntries = getAppearanceFontAreaEntries(entries)
  const isSearching = normalizeSettingsSearchQuery(searchQuery).length > 0
  const titleMatches = isSearching && matchesSettingsSearch(searchQuery, { title })
  const source: FontPickerSource = {
    suggestions: fontSuggestions,
    onRequestSuggestions: onRequestFontSuggestions
  }

  const systemDefault = t(
    'auto.components.settings.VoiceMicrophoneSetting.systemDefault',
    'System default'
  )
  const followGlobal = t('settings.pages.appearance.useGlobalFont', 'Use global font')
  const followTerminal = t('settings.pages.appearance.useTerminalFont', 'Use terminal')
  const hasGlobal = resolveGlobalFontFamily(settings) !== ''
  const appFont = explicitAppFontFamily(settings)
  const chat = resolveNativeChatAppearanceSettings(settings.nativeChatAppearance)
  const interfaceDefault = hasGlobal ? followGlobal : systemDefault
  const chatDefault = hasGlobal
    ? followGlobal
    : appFont
      ? t('settings.pages.appearance.useInterfaceFont', 'Use interface')
      : systemDefault
  const terminalDefault = defaultTerminalFontFamily(getRendererAppPlatform())
  const chatFont = chat.fontFamily || chatDefault
  const areas: { area: FontArea; title: string; value: string; rows: React.ReactNode }[] = [
    {
      area: 'interface',
      title: t('auto.components.settings.AppearancePane.interfaceTitle', 'Interface'),
      value: appFont || interfaceDefault,
      rows: (
        <InterfaceFontRows
          settings={settings}
          updateSettings={updateSettings}
          entries={entries}
          source={source}
          defaultLabel={interfaceDefault}
          forceVisible={titleMatches}
        />
      )
    },
    {
      area: 'chat',
      title: t('settings.pages.appearance.chatFonts', 'Chat'),
      value: chat.matchTerminalInterface
        ? followTerminal
        : chat.codeFontFamily
          ? `${chatFont} · ${chat.codeFontFamily}`
          : chatFont,
      rows: (
        <ChatFontRows
          settings={settings}
          updateSettings={updateSettings}
          entries={entries}
          source={source}
          textDefaultLabel={chatDefault}
          codeDefaultLabel={
            hasGlobal ? followGlobal : t('settings.pages.appearance.systemMono', 'System mono')
          }
          followTerminalLabel={followTerminal}
          forceVisible={titleMatches}
          isSearching={isSearching}
        />
      )
    },
    {
      area: 'terminal',
      title: t('auto.components.settings.Settings.3de4bbb841', 'Terminal'),
      value: settings.terminalFontFamily || terminalDefault,
      rows: (
        <TerminalFontRows
          settings={settings}
          updateSettings={updateSettings}
          entries={entries}
          source={source}
          defaultFont={terminalDefault}
          forceVisible={titleMatches}
        />
      )
    },
    {
      area: 'editor',
      title: t('settings.general.editorGroups.editor', 'Editor'),
      value: settings.editorFontFamily || followTerminal,
      rows: (
        <EditorFontRows
          settings={settings}
          updateSettings={updateSettings}
          entries={entries}
          source={source}
          followTerminalLabel={followTerminal}
          forceVisible={titleMatches}
        />
      )
    }
  ]
  const matchingAreas = areas.filter(
    ({ area }) => titleMatches || matchesSettingsSearch(searchQuery, areaEntries[area])
  )
  if (matchingAreas.length === 0 && !matchesSettingsSearch(searchQuery, entries.global)) {
    return null
  }

  const requestReset = async (): Promise<void> => {
    const confirmed = await confirm({
      title: t('settings.pages.appearance.resetFontsTitle', 'Reset fonts and typography?'),
      description: t(
        'settings.pages.appearance.resetFontsDescription',
        'Reset all font families, sizes, spacing and typography preferences.'
      ),
      confirmLabel: t('settings.pages.appearance.resetFontsConfirm', 'Reset')
    })
    if (confirmed) {
      resetTypography(updateSettings)
    }
  }

  return (
    <SettingsGroup
      title={title}
      action={
        <Button variant="ghost-muted" size="xs" onClick={() => void requestReset()}>
          {t('settings.pages.appearance.resetFonts', 'Reset fonts')}
        </Button>
      }
    >
      <FontPickerRow
        entry={entries.global}
        description={entries.global.description}
        forceVisible={titleMatches}
        value={settings.globalFontFamily ?? ''}
        defaultLabel={systemDefault}
        source={source}
        onChange={(globalFontFamily) => updateSettings({ globalFontFamily })}
      />
      {matchingAreas.map(({ area, title: areaTitle, value, rows }) => (
        <FontAreaDisclosure
          key={area}
          title={areaTitle}
          value={value}
          open={openArea === area}
          forceOpen={isSearching}
          onOpenChange={(open) => setOpenArea(open ? area : null)}
        >
          {rows}
        </FontAreaDisclosure>
      ))}
    </SettingsGroup>
  )
}
