import type React from 'react'
import { useLayoutEffect, useState } from 'react'

import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'

import { AppearanceInterfaceSection } from './AppearanceInterfaceSection'
import { AppearanceFontsSection } from './fonts/AppearanceFontsSection'
import {
  getAppearanceFontSearchEntries,
  getAppearanceFontsTitle
} from './fonts/appearance-fonts-search'
import { AppearanceWindowGlassSection } from './AppearanceWindowGlassSection'
import { AppearanceWindowSidebarSection } from './AppearanceWindowSidebarSection'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { matchesSettingsSearch } from '../search/settings-search'
import { useAppStore } from '../../../store/index'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import {
  isWorktreeCardStyleInSettings,
  selectDrawsNewWorktreeCards
} from '@/store/appearance/worktree-card-style'
import { getWorktreeCardStyleEntry } from './appearance-worktree-card-style-search'
import { USAGE_PERCENTAGE_DISPLAY_SETTING_ID } from './appearance-usage-percentage-search'
import { getAppIconEntries } from './appearance-app-icon-search'
import {
  getCodeEditorThemeEntries,
  getLanguageEntries,
  getLayoutEntries,
  getStatusBarEntries,
  getThemeEntries,
  getTilingWindowModeEntry,
  getTitlebarEntries,
  getZoomEntries
} from './appearance-search'
import { getMenuBarIconEntries, getSystemTrayEntries } from './appearance-system-presence-search'
import {
  getSidebarEntries,
  getLeftSidebarAppearanceEntry,
  getWorkspaceCardLayoutEntry
} from './appearance-sidebar-search'
import { getReduceVisualEffectsEntries } from './appearance-reduce-visual-effects-search'
import { getWindowGlassEntries } from './appearance-window-glass-search'
import {
  getPluginIconThemeSearchEntry,
  getThemeSlotSearchEntries
} from './appearance-theme-slot-search'
import { getTerminalAppearanceSearchEntries } from '../terminal/terminal-search'
import { TerminalAppearanceSection } from '../terminal/appearance/TerminalAppearanceSection'
import type { UseTerminalConfigImportReturn } from '../terminal/configuration/useTerminalConfigImport'
import type { UseWarpThemeImportReturn } from '../terminal/themes/useWarpThemeImport'
import { getRendererAppPlatform } from '@/app-shell/platform/renderer-app-platform'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { SHOW_UI_LANGUAGE_SETTING } from '@/i18n/supported-languages'
import { useTranslate } from '@/i18n/use-translate'
import {
  LOCAL_SETTINGS_HOST_SCOPE,
  type SettingsHostScope
} from '../host-scope/settings-host-scope'
import { appStoreActions } from '@/store/actions'
import { usePluginIconThemeStore } from '@/store/plugins/appearance/plugin-icon-themes'

type AppearancePaneProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  applyTheme: (theme: 'system' | 'dark' | 'light') => void
  fontSuggestions: string[]
  terminalFontSuggestions: string[]
  onRequestFontSuggestions?: () => void
  systemPrefersDark: boolean
  terminalConfigImport: UseTerminalConfigImportReturn
  warpThemes: UseWarpThemeImportReturn
  hostScope?: SettingsHostScope
}

export function AppearancePane({
  settings,
  updateSettings,
  applyTheme,
  fontSuggestions,
  terminalFontSuggestions,
  onRequestFontSuggestions,
  systemPrefersDark,
  terminalConfigImport,
  warpThemes,
  hostScope = LOCAL_SETTINGS_HOST_SCOPE
}: AppearancePaneProps): React.JSX.Element {
  const t = useTranslate()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const appearanceAccordionDeepLink = useAppStoreKey('appearanceAccordionDeepLink')
  const clearAppearanceAccordionDeepLink = appStoreActions.clearAppearanceAccordionDeepLink
  const isWebClient = isWebClientLocation()
  // Web clients have no local system tray; require desktop Electron.
  const supportsSystemTray = ['win32', 'linux'].includes(getRendererAppPlatform()) && !isWebClient
  const isDesktopMac = getRendererAppPlatform() === 'darwin' && !isWebClient
  const tilingWindowModeEntry =
    getRendererAppPlatform() === 'linux' && !isWebClient ? getTilingWindowModeEntry(t) : undefined
  // The new card style ignores the layout, and switching it would reset the user's card picks.
  const drawsNewWorktreeCards = useAppStore(selectDrawsNewWorktreeCards)
  const workspaceCardLayoutEntry = drawsNewWorktreeCards ? undefined : getWorkspaceCardLayoutEntry()
  const worktreeCardStyleEntry = isWorktreeCardStyleInSettings(settings)
    ? getWorktreeCardStyleEntry()
    : undefined
  const hasPluginIconThemes = usePluginIconThemeStore((state) => state.entries.length > 0)
  const [revealStatusBar, setRevealStatusBar] = useState(false)

  useLayoutEffect(() => {
    if (!appearanceAccordionDeepLink) {
      return
    }
    setRevealStatusBar(true)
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
  const windowGlassTitle = t('settings.windowGlass.title', 'Window & glass')
  const windowGlassDescription = t(
    'settings.windowGlass.description',
    'Global window blur, translucency, and visual effects across chat, sidebars, and terminals.'
  )
  const sidebarStatusBarTitle = t(
    'settings.appearance.sidebarStatusBarTitle',
    'Sidebar & status bar'
  )
  const windowSidebarSummary = t(
    'auto.components.settings.AppearancePane.windowSidebarSummary',
    'Sidebar, status bar, and file explorer'
  )
  const terminalTitle = t('auto.components.settings.AppearancePane.terminalTitle', 'Terminal')

  const fontsTitle = getAppearanceFontsTitle(t)
  const fontsSearchEntries = [{ title: fontsTitle }, ...getAppearanceFontSearchEntries()]
  const interfaceSearchEntries = [
    { title: interfaceTitle },
    ...getThemeEntries(),
    ...Object.values(getThemeSlotSearchEntries()),
    ...(hasPluginIconThemes ? [getPluginIconThemeSearchEntry()] : []),
    ...getCodeEditorThemeEntries(),
    ...getZoomEntries(),
    ...(SHOW_UI_LANGUAGE_SETTING ? getLanguageEntries() : []),
    ...getTitlebarEntries(),
    ...getSystemTrayEntries({ showSystemTray: supportsSystemTray }),
    ...getMenuBarIconEntries({ showMenuBarIcon: isDesktopMac }),
    ...getAppIconEntries()
  ]
  const windowGlassSearchEntries = [
    { title: windowGlassTitle, description: windowGlassDescription },
    ...getWindowGlassEntries(),
    ...getReduceVisualEffectsEntries(),
    ...(tilingWindowModeEntry ? [tilingWindowModeEntry] : [])
  ]
  const sidebarSearchEntries = [
    { title: sidebarStatusBarTitle, description: windowSidebarSummary },
    ...getStatusBarEntries(),
    ...getSidebarEntries(),
    ...getLayoutEntries(),
    getLeftSidebarAppearanceEntry(),
    ...(worktreeCardStyleEntry ? [worktreeCardStyleEntry] : []),
    ...(workspaceCardLayoutEntry ? [workspaceCardLayoutEntry] : [])
  ]
  const terminalSearchEntries = [
    { title: terminalTitle },
    ...getTerminalAppearanceSearchEntries({
      showDesktopThemeImports: !isWebClient
    })
  ]

  const fontsMatches = matchesSettingsSearch(searchQuery, fontsSearchEntries)
  const fontsLabelMatches = matchesSettingsSearch(searchQuery, { title: fontsTitle })
  const interfaceMatches = matchesSettingsSearch(searchQuery, interfaceSearchEntries)
  const windowGlassMatches = matchesSettingsSearch(searchQuery, windowGlassSearchEntries)
  const sidebarMatches = matchesSettingsSearch(searchQuery, sidebarSearchEntries)
  const terminalMatches = matchesSettingsSearch(searchQuery, terminalSearchEntries)
  const interfaceLabelMatches = matchesSettingsSearch(searchQuery, { title: interfaceTitle })
  const windowGlassLabelMatches = matchesSettingsSearch(searchQuery, {
    title: windowGlassTitle,
    description: windowGlassDescription
  })
  const sidebarLabelMatches = matchesSettingsSearch(searchQuery, {
    title: sidebarStatusBarTitle,
    description: windowSidebarSummary
  })
  const terminalLabelMatches = matchesSettingsSearch(searchQuery, { title: terminalTitle })

  return (
    <>
      {fontsMatches ? (
        <SettingsGroup title={fontsTitle}>
          <AppearanceFontsSection
            settings={settings}
            updateSettings={updateSettings}
            fontSuggestions={fontSuggestions}
            terminalFontSuggestions={terminalFontSuggestions}
            onRequestFontSuggestions={onRequestFontSuggestions}
            forceVisiblePrimary={fontsLabelMatches}
          />
        </SettingsGroup>
      ) : null}

      {interfaceMatches ? (
        <SettingsGroup title={interfaceTitle}>
          <AppearanceInterfaceSection
            settings={settings}
            updateSettings={updateSettings}
            applyTheme={applyTheme}
            isDesktopMac={isDesktopMac}
            supportsSystemTray={supportsSystemTray}
            systemPrefersDark={systemPrefersDark}
            forceVisiblePrimary={interfaceLabelMatches}
          />
        </SettingsGroup>
      ) : null}

      {windowGlassMatches ? (
        <SettingsGroup title={windowGlassTitle} description={windowGlassDescription}>
          <AppearanceWindowGlassSection
            settings={settings}
            updateSettings={updateSettings}
            tilingWindowModeEntry={tilingWindowModeEntry}
            forceVisiblePrimary={windowGlassLabelMatches}
          />
        </SettingsGroup>
      ) : null}

      {sidebarMatches ? (
        <SettingsGroup title={sidebarStatusBarTitle}>
          <AppearanceWindowSidebarSection
            settings={settings}
            updateSettings={updateSettings}
            worktreeCardStyleEntry={worktreeCardStyleEntry}
            workspaceCardLayoutEntry={workspaceCardLayoutEntry}
            forceOpenDetails={revealStatusBar}
            forceVisiblePrimary={sidebarLabelMatches}
          />
        </SettingsGroup>
      ) : null}

      {terminalMatches ? (
        <SettingsGroup title={terminalTitle}>
          <TerminalAppearanceSection
            settings={settings}
            updateSettings={updateSettings}
            systemPrefersDark={systemPrefersDark}
            terminalConfigImport={terminalConfigImport}
            warpThemes={warpThemes}
            forceVisiblePrimary={terminalLabelMatches}
            hostScope={hostScope}
          />
        </SettingsGroup>
      ) : null}
    </>
  )
}
