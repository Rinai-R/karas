import type React from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  isWorktreeCardStyleInSettings,
  selectDrawsNewWorktreeCards
} from '@/store/appearance/worktree-card-style'
import { useAppStoreFields, useAppStoreKey } from '@/store/use-app-store-keys'
import { usePluginIconThemeStore } from '@/store/plugins/appearance/plugin-icon-themes'
import { getRendererAppPlatform } from '@/app-shell/platform/renderer-app-platform'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { useTranslate } from '@/i18n/use-translate'
import { isFloatingWorkspaceInSettings } from '../../../../../shared/settings/floating-workspace-cohort'
import { FloatingWorkspaceRows } from '../floating-workspaces/FloatingWorkspaceRows'
import { getFloatingWorkspaceSearchEntries } from '../floating-workspaces/floating-workspace-search'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../search/settings-search'
import { SettingsGroup, SettingsGroupSubsection } from '../section-layout/SettingsGroup'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { AppearanceInterfaceAdvancedRows } from './AppearanceInterfaceAdvancedRows'
import { AppearanceWindowAdvancedRows } from './AppearanceWindowAdvancedRows'
import { AppearanceWindowSidebarSection } from './AppearanceWindowSidebarSection'
import { getCustomAppIconEntry } from './appearance-app-icon-search'
import { getReduceVisualEffectsEntry } from './appearance-reduce-visual-effects-search'
import {
  getCodeEditorThemeEntries,
  getLayoutEntries,
  getStatusBarEntries,
  getTilingWindowModeEntry,
  getZoomEntries
} from './appearance-search'
import { getSidebarEntries, getWorkspaceCardLayoutEntry } from './appearance-sidebar-search'
import { getMenuBarIconEntries, getSystemTrayEntries } from './appearance-system-presence-search'
import {
  getPluginIconThemeSearchEntry,
  getThemeSlotSearchEntries
} from './appearance-theme-slot-search'
import { getWindowGlassEntriesByKey } from './appearance-window-glass-search'
import { getWorktreeCardStyleEntry } from './appearance-worktree-card-style-search'
import type { AppIconChoice } from './use-app-icon-choice'

export function AppearanceAdvancedSettings({
  settings,
  updateSettings,
  systemPrefersDark,
  appIcon,
  open,
  onOpenChange
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  systemPrefersDark: boolean
  appIcon: AppIconChoice
  open: boolean
  onOpenChange: (open: boolean) => void
}): React.JSX.Element | null {
  const t = useTranslate()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const isSearching = normalizeSettingsSearchQuery(searchQuery).length > 0
  const isWebClient = isWebClientLocation()
  const platform = getRendererAppPlatform()
  // Web clients have no local system tray; require desktop Electron.
  const supportsSystemTray = ['win32', 'linux'].includes(platform) && !isWebClient
  const isDesktopMac = platform === 'darwin' && !isWebClient
  const tilingWindowModeEntry =
    platform === 'linux' && !isWebClient ? getTilingWindowModeEntry(t) : undefined
  // The new card style ignores the layout, and switching it would reset the user's card picks.
  const drawsNewWorktreeCards = useAppStoreFields(
    ['settings', 'worktreeCardsIntroChoice'],
    selectDrawsNewWorktreeCards
  )
  const workspaceCardLayoutEntry = drawsNewWorktreeCards ? undefined : getWorkspaceCardLayoutEntry()
  const worktreeCardStyleEntry = isWorktreeCardStyleInSettings(settings)
    ? getWorktreeCardStyleEntry()
    : undefined
  const hasPluginIconThemes = usePluginIconThemeStore((state) => state.entries.length > 0)
  // New profiles never get the floating workspace.
  const floatingWorkspaceEntries = isFloatingWorkspaceInSettings(settings)
    ? getFloatingWorkspaceSearchEntries({ includeBrowser: !isWebClient })
    : []
  const { material, backgroundOpacity } = getWindowGlassEntriesByKey(t)
  const matches = matchesSettingsSearch(searchQuery, [
    ...Object.values(getThemeSlotSearchEntries()),
    ...getCodeEditorThemeEntries(),
    ...(hasPluginIconThemes ? [getPluginIconThemeSearchEntry()] : []),
    ...(isWebClient ? [] : [getCustomAppIconEntry(), material]),
    ...getZoomEntries(),
    ...getSystemTrayEntries({ showSystemTray: supportsSystemTray }),
    ...getMenuBarIconEntries({ showMenuBarIcon: isDesktopMac }),
    backgroundOpacity,
    getReduceVisualEffectsEntry(t),
    ...(tilingWindowModeEntry ? [tilingWindowModeEntry] : []),
    ...getStatusBarEntries(),
    ...getSidebarEntries(),
    ...getLayoutEntries(),
    ...(worktreeCardStyleEntry ? [worktreeCardStyleEntry] : []),
    ...(workspaceCardLayoutEntry ? [workspaceCardLayoutEntry] : []),
    ...floatingWorkspaceEntries
  ])
  if (isSearching && !matches) {
    return null
  }

  return (
    <SettingsGroup>
      <SettingsGroupDisclosure open={open} onOpenChange={onOpenChange} forceOpen={isSearching}>
        <AppearanceInterfaceAdvancedRows
          settings={settings}
          updateSettings={updateSettings}
          appIcon={appIcon}
          isDesktopMac={isDesktopMac}
          supportsSystemTray={supportsSystemTray}
          systemPrefersDark={systemPrefersDark}
        />
        <AppearanceWindowAdvancedRows
          settings={settings}
          updateSettings={updateSettings}
          tilingWindowModeEntry={tilingWindowModeEntry}
        />
        <AppearanceWindowSidebarSection
          settings={settings}
          updateSettings={updateSettings}
          worktreeCardStyleEntry={worktreeCardStyleEntry}
          workspaceCardLayoutEntry={workspaceCardLayoutEntry}
        />
        {floatingWorkspaceEntries.length > 0 ? (
          <SettingsGroupSubsection
            title={t('auto.hooks.useSettingsNavigationMetadata.65b19f5bde', 'Floating Workspace')}
          >
            <FloatingWorkspaceRows settings={settings} updateSettings={updateSettings} />
          </SettingsGroupSubsection>
        ) : null}
      </SettingsGroupDisclosure>
    </SettingsGroup>
  )
}
