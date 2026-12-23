import type React from 'react'
import { useLayoutEffect, useState } from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { SHOW_UI_LANGUAGE_SETTING } from '@/i18n/supported-languages'
import { useTranslate } from '@/i18n/use-translate'
import { appStoreActions } from '@/store/actions'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { matchesSettingsSearch } from '../search/settings-search'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { AppearanceAdvancedSettings } from './AppearanceAdvancedSettings'
import { AppearanceInterfaceSection } from './AppearanceInterfaceSection'
import { AppearanceWindowGlassSection } from './AppearanceWindowGlassSection'
import { getAppIconEntry } from './appearance-app-icon-search'
import { getLanguageEntries, getThemeEntries } from './appearance-search'
import { USAGE_PERCENTAGE_DISPLAY_SETTING_ID } from './appearance-usage-percentage-search'
import { getWindowGlassEntriesByKey } from './appearance-window-glass-search'
import { AppearanceFontsSection } from './fonts/AppearanceFontsSection'
import { useAppIconChoice } from './use-app-icon-choice'

type AppearancePaneProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  applyTheme: (theme: 'system' | 'dark' | 'light') => void
  fontSuggestions: string[]
  onRequestFontSuggestions?: () => void
  systemPrefersDark: boolean
}

export function AppearancePane({
  settings,
  updateSettings,
  applyTheme,
  fontSuggestions,
  onRequestFontSuggestions,
  systemPrefersDark
}: AppearancePaneProps): React.JSX.Element {
  const t = useTranslate()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const appearanceAccordionDeepLink = useAppStoreKey('appearanceAccordionDeepLink')
  const clearAppearanceAccordionDeepLink = appStoreActions.clearAppearanceAccordionDeepLink
  const appIcon = useAppIconChoice(settings.appIcon, (icon) => updateSettings({ appIcon: icon }))
  const [advancedOpen, setAdvancedOpen] = useState(false)

  useLayoutEffect(() => {
    if (!appearanceAccordionDeepLink) {
      return
    }
    setAdvancedOpen(true)
    clearAppearanceAccordionDeepLink()
    const frameId = requestAnimationFrame(() => {
      document
        .getElementById(USAGE_PERCENTAGE_DISPLAY_SETTING_ID)
        ?.scrollIntoView({ block: 'nearest' })
    })
    return () => {
      cancelAnimationFrame(frameId)
    }
  }, [appearanceAccordionDeepLink, clearAppearanceAccordionDeepLink])

  const interfaceTitle = t('auto.components.settings.AppearancePane.interfaceTitle', 'Interface')
  const windowTitle = t('auto.components.settings.TerminalWindowSection.b96ba13ed1', 'Window')
  const { glass, opacity } = getWindowGlassEntriesByKey(t)
  const interfaceMatches = matchesSettingsSearch(searchQuery, [
    { title: interfaceTitle },
    ...(SHOW_UI_LANGUAGE_SETTING ? getLanguageEntries() : []),
    ...getThemeEntries(),
    getAppIconEntry()
  ])
  const windowMatches =
    !isWebClientLocation() &&
    matchesSettingsSearch(searchQuery, [{ title: windowTitle }, glass, opacity])

  return (
    <>
      {interfaceMatches ? (
        <SettingsGroup title={interfaceTitle}>
          <AppearanceInterfaceSection
            settings={settings}
            updateSettings={updateSettings}
            applyTheme={applyTheme}
            appIcon={appIcon}
            forceVisiblePrimary={matchesSettingsSearch(searchQuery, { title: interfaceTitle })}
          />
        </SettingsGroup>
      ) : null}

      {windowMatches ? (
        <SettingsGroup title={windowTitle}>
          <AppearanceWindowGlassSection
            settings={settings}
            updateSettings={updateSettings}
            forceVisiblePrimary={matchesSettingsSearch(searchQuery, { title: windowTitle })}
          />
        </SettingsGroup>
      ) : null}

      <AppearanceFontsSection
        settings={settings}
        updateSettings={updateSettings}
        fontSuggestions={fontSuggestions}
        onRequestFontSuggestions={onRequestFontSuggestions}
      />

      <AppearanceAdvancedSettings
        settings={settings}
        updateSettings={updateSettings}
        systemPrefersDark={systemPrefersDark}
        appIcon={appIcon}
        open={advancedOpen}
        onOpenChange={setAdvancedOpen}
      />
    </>
  )
}
