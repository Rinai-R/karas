import type React from 'react'

import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { SettingsGroupNestedRows, SettingsGroupSubsection } from '../section-layout/SettingsGroup'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import {
  SettingsRow,
  SettingsSegmentedControl,
  SettingsSwitchRow
} from '../form-controls/SettingsFormControls'
import { useAvailableStatusBarToggles } from '../../status-bar/composition/use-available-status-bar-toggles'
import { getLayoutEntries, getFollowSymlinkedDirectoriesEntry } from './appearance-search'
import {
  getSidebarPanelsEntry,
  getLeftSidebarAppearanceEntry,
  getShowPinnedWorktreesInGroupsEntry
} from './appearance-sidebar-search'
import { getStatusBarToggles } from './appearance-status-bar-search'
import {
  getUsagePercentageDisplayEntry,
  USAGE_PERCENTAGE_DISPLAY_SETTING_ID
} from './appearance-usage-percentage-search'

import { LeftSidebarAppearanceSetting } from './LeftSidebarAppearanceSetting'
import { getStatusBarUsageFormatEntry } from './appearance-status-bar-usage-format-search'
import { StatusBarUsageFormatSetting } from './StatusBarUsageFormatSetting'
import { AppearanceStatusBarToggles } from './AppearanceStatusBarToggles'
import { WorktreeCardStyleSetting } from './WorktreeCardStyleSetting'

import { useTranslate } from '@/i18n/use-translate'
import {
  matchesSettingsSearch,
  normalizeSettingsSearchQuery,
  type SettingsSearchEntry
} from '../search/settings-search'
import { appStoreActions } from '@/store/actions'
import { useAppStore } from '@/store'
import { resetSidebarPanels, setPanelShown, sidebarPanels } from '../../app-rail/sidebar-panels'
import { useSidebarPanels } from '../../app-rail/use-sidebar-panels'
import { Button } from '@/components/ui/button'

type AppearanceWindowSidebarSectionProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  worktreeCardStyleEntry?: SettingsSearchEntry
  /** Absent when the drawn cards ignore the layout. */
  workspaceCardLayoutEntry?: SettingsSearchEntry
  forceOpenDetails?: boolean
  forceVisiblePrimary?: boolean
}

/** Sidebar & Status Bar appearance section: sidebar tint on top, status bar/buttons/explorer collapsed under Advanced. */
export function AppearanceWindowSidebarSection({
  settings,
  updateSettings,
  worktreeCardStyleEntry,
  workspaceCardLayoutEntry,
  forceOpenDetails = false,
  forceVisiblePrimary = false
}: AppearanceWindowSidebarSectionProps): React.JSX.Element {
  const t = useTranslate()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const isSearching = normalizeSettingsSearchQuery(searchQuery).length > 0
  const statusBarItems = useAppStoreKey('statusBarItems')
  const toggleStatusBarItem = appStoreActions.toggleStatusBarItem
  const usagePercentageDisplay = useAppStoreKey('usagePercentageDisplay')
  const setUsagePercentageDisplay = appStoreActions.setUsagePercentageDisplay
  const recordFeatureInteraction = appStoreActions.recordFeatureInteraction
  const setWorktreeCardMode = appStoreActions.setWorktreeCardMode
  const visibleStatusBarToggles = useAvailableStatusBarToggles(getStatusBarToggles())
  const usagePercentageDisplayEntry = getUsagePercentageDisplayEntry()
  const statusBarUsageFormatEntry = getStatusBarUsageFormatEntry()
  const statusBarUsageFormat = useAppStoreKey('statusBarUsageFormat')
  const setStatusBarUsageFormat = appStoreActions.setStatusBarUsageFormat
  const leftSidebarAppearanceEntry = getLeftSidebarAppearanceEntry()
  const { available, shown } = useSidebarPanels()
  const panelsEntry = getSidebarPanelsEntry()
  const layoutEntries = getLayoutEntries()
  const followSymlinkEntry = getFollowSymlinkedDirectoriesEntry(t)
  const statusBarTitle = t('auto.components.settings.AppearancePane.3a5d06686d', 'Status bar')
  const statusBarDescription = t(
    'auto.components.settings.AppearancePane.statusBarDescription',
    'Choose which indicators appear in the status bar.'
  )
  const statusBarKeywords = ['status bar', 'indicators']
  const statusBarSectionMatches = matchesSettingsSearch(searchQuery, {
    title: statusBarTitle,
    description: statusBarDescription,
    keywords: statusBarKeywords
  })
  const statusBarControlMatches =
    matchesSettingsSearch(searchQuery, usagePercentageDisplayEntry) ||
    matchesSettingsSearch(searchQuery, statusBarUsageFormatEntry) ||
    visibleStatusBarToggles.some((toggle) =>
      matchesSettingsSearch(searchQuery, {
        title: toggle.title,
        description: toggle.description,
        keywords: toggle.keywords
      })
    )
  const sidebarAdvancedMatches = matchesSettingsSearch(searchQuery, [
    ...(workspaceCardLayoutEntry ? [workspaceCardLayoutEntry] : []),
    getShowPinnedWorktreesInGroupsEntry()
  ])
  const fileExplorerAdvancedMatches = matchesSettingsSearch(searchQuery, layoutEntries)
  const showStatusBarControls = !isSearching || statusBarSectionMatches || statusBarControlMatches
  const showSidebarAdvanced = !isSearching || sidebarAdvancedMatches
  const showFileExplorerAdvanced = !isSearching || fileExplorerAdvancedMatches
  const showAdvanced = showStatusBarControls || showSidebarAdvanced || showFileExplorerAdvanced
  const forceOpenAdvanced =
    forceOpenDetails ||
    (isSearching &&
      (statusBarSectionMatches ||
        statusBarControlMatches ||
        sidebarAdvancedMatches ||
        fileExplorerAdvancedMatches))

  return (
    <>
      <SearchableSetting
        title={leftSidebarAppearanceEntry.title}
        description={leftSidebarAppearanceEntry.description}
        keywords={leftSidebarAppearanceEntry.keywords}
        className="space-y-2"
        forceVisible={forceVisiblePrimary}
      >
        <LeftSidebarAppearanceSetting settings={settings} updateSettings={updateSettings} />
      </SearchableSetting>

      <SearchableSetting id="sidebar-panels" {...panelsEntry} forceVisible={forceVisiblePrimary}>
        <SettingsGroupSubsection title={panelsEntry.title}>
          <SettingsGroupNestedRows>
            {available.map((id) => (
              <SettingsSwitchRow
                key={id}
                label={sidebarPanels[id].label(t)}
                checked={shown.includes(id)}
                onChange={() => setPanelShown(useAppStore.getState(), id, !shown.includes(id))}
              />
            ))}
            <Button
              variant="outline"
              size="sm"
              className="my-2"
              onClick={() => resetSidebarPanels(useAppStore.getState(), available)}
            >
              {t('sidebarPanels.reset', 'Reset defaults')}
            </Button>
          </SettingsGroupNestedRows>
        </SettingsGroupSubsection>
      </SearchableSetting>

      {worktreeCardStyleEntry ? (
        <WorktreeCardStyleSetting
          entry={worktreeCardStyleEntry}
          settings={settings}
          updateSettings={updateSettings}
          forceVisible={forceVisiblePrimary}
        />
      ) : null}

      {showAdvanced ? (
        <SettingsGroupDisclosure
          description={t(
            'settings.appearance.moreSidebarStatusDescription',
            'Status bar indicators, sidebar buttons, and file explorer'
          )}
          forceOpen={forceOpenAdvanced}
        >
          {showStatusBarControls ? (
            <SettingsGroupSubsection title={statusBarTitle} description={statusBarDescription}>
              <SettingsGroupNestedRows>
                <SearchableSetting
                  id={USAGE_PERCENTAGE_DISPLAY_SETTING_ID}
                  title={usagePercentageDisplayEntry.title}
                  description={usagePercentageDisplayEntry.description}
                  keywords={usagePercentageDisplayEntry.keywords}
                >
                  <SettingsRow
                    label={usagePercentageDisplayEntry.title}
                    description={usagePercentageDisplayEntry.description}
                    control={
                      <SettingsSegmentedControl
                        ariaLabel={usagePercentageDisplayEntry.title}
                        value={usagePercentageDisplay}
                        onChange={setUsagePercentageDisplay}
                        options={[
                          {
                            value: 'used',
                            label: t(
                              'auto.components.settings.AppearanceWindowSidebarSection.usagePercentageDisplayUsed',
                              'Used'
                            )
                          },
                          {
                            value: 'remaining',
                            label: t(
                              'auto.components.settings.AppearanceWindowSidebarSection.usagePercentageDisplayRemaining',
                              'Remaining'
                            )
                          }
                        ]}
                      />
                    }
                  />
                </SearchableSetting>

                <SearchableSetting
                  title={statusBarUsageFormatEntry.title}
                  description={statusBarUsageFormatEntry.description}
                  keywords={statusBarUsageFormatEntry.keywords}
                  className="space-y-2"
                >
                  <StatusBarUsageFormatSetting
                    format={statusBarUsageFormat}
                    onChange={setStatusBarUsageFormat}
                  />
                </SearchableSetting>

                <AppearanceStatusBarToggles
                  toggles={visibleStatusBarToggles}
                  statusBarItems={statusBarItems}
                  toggleStatusBarItem={toggleStatusBarItem}
                  recordFeatureInteraction={recordFeatureInteraction}
                />
              </SettingsGroupNestedRows>
            </SettingsGroupSubsection>
          ) : null}
          {showSidebarAdvanced ? (
            <SettingsGroupSubsection
              title={t('auto.components.settings.AppearancePane.dc29f3cc0d', 'Sidebar')}
            >
              {workspaceCardLayoutEntry ? (
                <SearchableSetting
                  title={workspaceCardLayoutEntry.title}
                  description={workspaceCardLayoutEntry.description}
                  keywords={workspaceCardLayoutEntry.keywords}
                >
                  <SettingsRow
                    label={workspaceCardLayoutEntry.title}
                    description={workspaceCardLayoutEntry.description}
                    control={
                      <SettingsSegmentedControl
                        value={settings.compactWorktreeCards ? 'compact' : 'detailed'}
                        onChange={(value) =>
                          setWorktreeCardMode(value === 'compact' ? 'Compact' : 'Default')
                        }
                        ariaLabel={workspaceCardLayoutEntry.title}
                        options={[
                          {
                            value: 'detailed',
                            label: t(
                              'auto.components.sidebar.SidebarWorkspaceOptionsMenu.cc17bd443b',
                              'Detailed'
                            )
                          },
                          {
                            value: 'compact',
                            label: t(
                              'auto.components.sidebar.SidebarWorkspaceOptionsMenu.25105b28cb',
                              'Compact'
                            )
                          }
                        ]}
                      />
                    }
                  />
                </SearchableSetting>
              ) : null}

              <SearchableSetting
                title={getShowPinnedWorktreesInGroupsEntry().title}
                description={getShowPinnedWorktreesInGroupsEntry().description}
                keywords={getShowPinnedWorktreesInGroupsEntry().keywords}
              >
                <SettingsSwitchRow
                  label={t(
                    'auto.components.settings.AppearancePane.showPinnedWorktreesInGroups.title',
                    'Also show pinned worktrees in their original lists'
                  )}
                  // This opt-in duplicates pinned worktrees into natural groups while preserving Pinned.
                  description={t(
                    'auto.components.settings.AppearancePane.showPinnedWorktreesInGroups.description',
                    'Pinned worktrees stay in Pinned and also appear in All, Project, Status, and PR.'
                  )}
                  checked={settings.showPinnedWorktreesInGroups === true}
                  onChange={() =>
                    updateSettings({
                      showPinnedWorktreesInGroups: !(settings.showPinnedWorktreesInGroups === true)
                    })
                  }
                />
              </SearchableSetting>
            </SettingsGroupSubsection>
          ) : null}

          {showFileExplorerAdvanced ? (
            <SettingsGroupSubsection
              title={t('auto.components.settings.AppearancePane.8e374ce9a3', 'File explorer')}
            >
              <SearchableSetting
                title={
                  layoutEntries[0]?.title ??
                  t('auto.components.settings.AppearancePane.7e958ee950', 'Show Git-ignored files')
                }
                description={layoutEntries[0]?.description}
                keywords={layoutEntries[0]?.keywords}
              >
                <SettingsSwitchRow
                  label={t(
                    'auto.components.settings.AppearancePane.7e958ee950',
                    'Show Git-ignored files'
                  )}
                  description={t(
                    'auto.components.settings.AppearancePane.gitIgnoredGlossary',
                    'Files matched by .gitignore.'
                  )}
                  checked={settings.showGitIgnoredFiles ?? true}
                  onChange={() =>
                    updateSettings({
                      showGitIgnoredFiles: !(settings.showGitIgnoredFiles ?? true)
                    })
                  }
                />
              </SearchableSetting>
              <SearchableSetting {...followSymlinkEntry}>
                <SettingsSwitchRow
                  label={followSymlinkEntry.title}
                  description={followSymlinkEntry.description}
                  checked={settings.followSymlinkedDirectories ?? false}
                  onChange={() =>
                    updateSettings({
                      followSymlinkedDirectories: !settings.followSymlinkedDirectories
                    })
                  }
                />
              </SearchableSetting>
            </SettingsGroupSubsection>
          ) : null}
        </SettingsGroupDisclosure>
      ) : null}
    </>
  )
}
