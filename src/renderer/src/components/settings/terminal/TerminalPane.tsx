import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  LOCAL_SETTINGS_HOST_SCOPE,
  type SettingsHostScope
} from '../host-scope/settings-host-scope'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../search/settings-search'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { appStoreActions } from '@/store/actions'
import { isMacUserAgent, isWindowsUserAgent } from '@/app-shell/platform/user-agent-platform'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import {
  DEFAULT_TERMINAL_SCROLL_SENSITIVITY,
  normalizeTerminalScrollSensitivity
} from '@/lib/pane-manager/pane-terminal-options'
import { useTranslate } from '@/i18n/use-translate'
import {
  SettingsRow,
  SettingsSegmentedControl,
  SettingsSwitchRow
} from '../form-controls/SettingsFormControls'
import { SettingsNavigationRow } from '../form-controls/SettingsNavigationRow'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroup, SettingsGroupSubsection } from '../section-layout/SettingsGroup'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { getManageSessionsSearchEntries } from './session-management/manage-sessions-search'
import {
  getTerminalDefaultShellSearchEntry,
  getTerminalShellArgumentsSearchEntry
} from './terminal-default-shell-search'
import {
  getTerminalAdvancedSearchEntries,
  getTerminalMacOptionSearchEntries,
  getTerminalMacYenSearchEntries
} from './platform/terminal-advanced-platform-search'
import { getTerminalPaneInteractionSearchEntries } from './appearance/terminal-pane-appearance-search'
import {
  getTerminalCursorSearchEntries,
  getTerminalRenderingSearchEntries
} from './appearance/terminal-typography-search'
import {
  getTerminalRightClickToPasteSearchEntry,
  getTerminalWindowsPowershellImplementationSearchEntry,
  getTerminalWindowsShellSearchEntry,
  getTerminalWindowsAdministratorSearchEntry
} from './platform/terminal-windows-search'
import {
  getTerminalScrollSpeedSearchEntry,
  getTerminalThemeSearchEntry,
  getTerminalTypographyLinkSearchEntry
} from './terminal-primary-search'
import {
  getTerminalAdvancedAppearanceSearchEntries,
  getTerminalPrimaryAppearanceSearchEntries
} from './terminal-search'
import type { UseTerminalConfigImportReturn } from './configuration/useTerminalConfigImport'
import type { UseWarpThemeImportReturn } from './themes/useWarpThemeImport'
import { ManageSessionsSection } from './session-management/ManageSessionsSection'
import { TerminalAdvancedSection } from './TerminalAdvancedSection'
import { TerminalDefaultShellSetting } from './TerminalDefaultShellSetting'
import { getPrimarySelectionPasteSearchEntries } from '../input/input-search'
import { TerminalInteractionSection } from './TerminalInteractionSection'
import { ScrollSpeedRow } from './TerminalScrollSpeedSlider'
import { TerminalShellArgumentsSetting } from './TerminalShellArgumentsSetting'
import { TerminalAppearanceSection } from './appearance/TerminalAppearanceSection'
import { TerminalRenderingSection } from './appearance/TerminalRenderingSection'
import { TerminalWindowsShellSection } from './platform/TerminalWindowsShellSection'
import { TerminalWindowsAdministratorSection } from './platform/TerminalWindowsAdministratorSection'
import { ServerTerminalThemeSetting, TerminalThemeSetting } from './themes/TerminalThemeSetting'
import { useServerTerminalThemes } from './themes/use-server-terminal-themes'

type TerminalPaneProps = {
  hostScope?: SettingsHostScope
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  systemPrefersDark: boolean
  terminalConfigImport: UseTerminalConfigImportReturn
  warpThemes: UseWarpThemeImportReturn
  scrollbackMode: 'preset' | 'custom'
  setScrollbackMode: (mode: 'preset' | 'custom') => void
  /** Whether PowerShell 7+ (pwsh.exe) is installed on the Windows host the shell controls describe. */
  pwshAvailable?: boolean
  /** Whether Git for Windows bash.exe is installed on the Windows host the shell controls describe. */
  gitBashAvailable?: boolean
  /** Whether this computer (on web: the paired server) runs Windows terminals; hides the local POSIX shell control. */
  isLocalWindowsHost?: boolean
  /** Whether the scoped Settings host runs Windows terminals; its launches also use the Windows shell controls. */
  isWindowsTerminalHost?: boolean
}

export function TerminalPane({
  hostScope = LOCAL_SETTINGS_HOST_SCOPE,
  settings,
  updateSettings,
  systemPrefersDark,
  terminalConfigImport,
  warpThemes,
  scrollbackMode,
  setScrollbackMode,
  pwshAvailable,
  gitBashAvailable = false,
  isLocalWindowsHost,
  isWindowsTerminalHost = false
}: TerminalPaneProps): React.JSX.Element {
  const t = useTranslate()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const serverThemes = useServerTerminalThemes(hostScope)
  const isWindows = isWindowsUserAgent()
  const isMac = isMacUserAgent()
  const showPosixShellSettings = !(isLocalWindowsHost ?? isWindows)
  const showWindowsShellSettings = !showPosixShellSettings || isWindowsTerminalHost
  const windowsShell = settings.terminalWindowsShell ?? 'powershell.exe'
  const showWindowsPowerShellImplementation =
    showWindowsShellSettings && windowsShell === 'powershell.exe'

  const themeEntry = getTerminalThemeSearchEntry()
  const typographyEntry = getTerminalTypographyLinkSearchEntry()
  const [cursorShapeEntry, cursorBlinkEntry] = getTerminalCursorSearchEntries()
  const scrollSpeedEntry = getTerminalScrollSpeedSearchEntry()
  const windowsShellEntry = getTerminalWindowsShellSearchEntry(showPosixShellSettings)

  const advancedSections = [
    showPosixShellSettings &&
    matchesSettingsSearch(searchQuery, getTerminalShellArgumentsSearchEntry(t)) ? (
      <TerminalShellArgumentsSetting
        key="shell-arguments"
        settings={settings}
        updateSettings={updateSettings}
      />
    ) : null,
    matchesSettingsSearch(
      searchQuery,
      getTerminalAdvancedAppearanceSearchEntries({
        showDesktopThemeImports: !isWebClientLocation()
      })
    ) ? (
      <TerminalAppearanceSection
        key="appearance"
        settings={settings}
        updateSettings={updateSettings}
        systemPrefersDark={systemPrefersDark}
        terminalConfigImport={terminalConfigImport}
        warpThemes={warpThemes}
        hostScope={hostScope}
        serverThemes={serverThemes}
      />
    ) : null,
    isWindows &&
    matchesSettingsSearch(searchQuery, getTerminalWindowsAdministratorSearchEntry()) ? (
      <SettingsGroupSubsection
        key="windows-administrator"
        title={t('auto.components.settings.DefaultWindowsProjectRuntimeSetting.windows', 'Windows')}
      >
        <TerminalWindowsAdministratorSection />
      </SettingsGroupSubsection>
    ) : null,
    matchesSettingsSearch(searchQuery, getTerminalRenderingSearchEntries()) ? (
      <TerminalRenderingSection
        key="rendering"
        settings={settings}
        updateSettings={updateSettings}
      />
    ) : null,
    matchesSettingsSearch(searchQuery, getTerminalPaneInteractionSearchEntries()) ||
    matchesSettingsSearch(searchQuery, getPrimarySelectionPasteSearchEntries()) ||
    matchesSettingsSearch(searchQuery, getTerminalRightClickToPasteSearchEntry()) ? (
      <TerminalInteractionSection
        key="pane-interaction"
        settings={settings}
        updateSettings={updateSettings}
        searchQuery={searchQuery}
      />
    ) : null,
    matchesSettingsSearch(searchQuery, getManageSessionsSearchEntries()) ? (
      <ManageSessionsSection key="manage-sessions" />
    ) : null,
    matchesSettingsSearch(searchQuery, getTerminalAdvancedSearchEntries()) ||
    (showWindowsPowerShellImplementation &&
      matchesSettingsSearch(
        searchQuery,
        getTerminalWindowsPowershellImplementationSearchEntry()
      )) ||
    (isMac &&
      (matchesSettingsSearch(searchQuery, getTerminalMacOptionSearchEntries()) ||
        matchesSettingsSearch(searchQuery, getTerminalMacYenSearchEntries()))) ? (
      <TerminalAdvancedSection
        key="advanced"
        hostScope={hostScope}
        settings={settings}
        updateSettings={updateSettings}
        scrollbackMode={scrollbackMode}
        setScrollbackMode={setScrollbackMode}
        searchQuery={searchQuery}
        showWindowsPowerShellImplementation={showWindowsPowerShellImplementation}
        pwshAvailable={pwshAvailable}
        isMac={isMac}
      />
    ) : null
  ].filter((section) => section !== null)

  return (
    <>
      {matchesSettingsSearch(searchQuery, getTerminalPrimaryAppearanceSearchEntries()) ? (
        <SettingsGroup title={t('settings.pages.terminal.appearanceGroup', 'Terminal appearance')}>
          <SearchableSetting {...themeEntry}>
            {hostScope.target.kind === 'environment' ? (
              <ServerTerminalThemeSetting themes={serverThemes} available={hostScope.available} />
            ) : (
              <TerminalThemeSetting
                settings={settings}
                updateSettings={updateSettings}
                systemPrefersDark={systemPrefersDark}
              />
            )}
          </SearchableSetting>
          <SearchableSetting {...typographyEntry}>
            <SettingsNavigationRow
              title={typographyEntry.title}
              value={`${settings.terminalFontFamily} · ${settings.terminalFontSize} px`}
              onClick={() =>
                appStoreActions.openSettingsTarget({
                  pane: 'appearance',
                  repoId: null,
                  sectionId: 'appearance-font-terminal'
                })
              }
            />
          </SearchableSetting>
          <SearchableSetting {...cursorShapeEntry}>
            <SettingsRow
              label={cursorShapeEntry.title}
              control={
                <SettingsSegmentedControl
                  ariaLabel={cursorShapeEntry.title}
                  value={settings.terminalCursorStyle}
                  onChange={(terminalCursorStyle) => updateSettings({ terminalCursorStyle })}
                  options={[
                    {
                      value: 'block',
                      label: t('settings.pages.terminal.cursorBlock', 'Block')
                    },
                    {
                      value: 'bar',
                      label: t(
                        'auto.components.settings.TerminalAppearanceSection.e070e8aeba',
                        'Bar'
                      )
                    },
                    {
                      value: 'underline',
                      label: t(
                        'auto.components.settings.TerminalAppearanceSection.2e5aec3cf6',
                        'Underline'
                      )
                    }
                  ]}
                />
              }
            />
          </SearchableSetting>
          <SearchableSetting {...cursorBlinkEntry}>
            <SettingsSwitchRow
              label={cursorBlinkEntry.title}
              checked={settings.terminalCursorBlink}
              onChange={(terminalCursorBlink) => updateSettings({ terminalCursorBlink })}
            />
          </SearchableSetting>
        </SettingsGroup>
      ) : null}

      {matchesSettingsSearch(searchQuery, [
        scrollSpeedEntry,
        ...(showPosixShellSettings ? [getTerminalDefaultShellSearchEntry(t)] : []),
        ...(showWindowsShellSettings ? [windowsShellEntry] : [])
      ]) ? (
        <SettingsGroup title={t('settings.pages.terminal.launchGroup', 'Scrolling & launch')}>
          <SearchableSetting {...scrollSpeedEntry}>
            <ScrollSpeedRow
              label={scrollSpeedEntry.title}
              value={normalizeTerminalScrollSensitivity(settings.terminalScrollSensitivity)}
              defaultValue={DEFAULT_TERMINAL_SCROLL_SENSITIVITY}
              min={0.5}
              max={3}
              step={0.05}
              onChange={(value) =>
                updateSettings({
                  terminalScrollSensitivity: normalizeTerminalScrollSensitivity(value)
                })
              }
            />
          </SearchableSetting>
          {showPosixShellSettings ? (
            <TerminalDefaultShellSetting settings={settings} updateSettings={updateSettings} />
          ) : null}
          {showWindowsShellSettings ? (
            <TerminalWindowsShellSection
              entry={windowsShellEntry}
              updateSettings={updateSettings}
              windowsShell={windowsShell}
              usesPwsh={
                pwshAvailable === true &&
                settings.terminalWindowsPowerShellImplementation !== 'powershell.exe'
              }
              gitBashAvailable={gitBashAvailable}
            />
          ) : null}
        </SettingsGroup>
      ) : null}

      {advancedSections.length > 0 ? (
        <SettingsGroup>
          <SettingsGroupDisclosure
            forceOpen={normalizeSettingsSearchQuery(searchQuery) !== ''}
            flush
          >
            {advancedSections}
          </SettingsGroupDisclosure>
        </SettingsGroup>
      ) : null}
    </>
  )
}
