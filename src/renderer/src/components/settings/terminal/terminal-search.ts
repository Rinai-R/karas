import { getPrimarySelectionPasteSearchEntries } from '../input/input-search'
import type { SettingsSearchEntry } from '../search/settings-search'
import {
  getTerminalAdvancedSearchEntries,
  getTerminalMacOptionSearchEntries,
  getTerminalMacYenSearchEntries
} from './platform/terminal-advanced-platform-search'
import { getTerminalConfigImportSearchEntries } from './configuration/terminal-config-import-search'
import {
  getTerminalPaneAppearanceSearchEntries,
  getTerminalPaneInteractionSearchEntries
} from './appearance/terminal-pane-appearance-search'
import {
  getClaudeCodeThemeSyncSearchEntry,
  getTerminalDarkThemeSearchEntries,
  getTerminalLightThemeSearchEntries,
  getTerminalThemeTargetSearchEntries,
  getTerminalWarpImportSearchEntries,
  getTerminalYamlImportSearchEntries
} from './themes/terminal-theme-search'
import {
  getTerminalCursorOpacitySearchEntries,
  getTerminalCursorSearchEntries,
  getTerminalRenderingSearchEntries,
  getTerminalTypographySearchEntries
} from './appearance/terminal-typography-search'
import {
  getTerminalRightClickToPasteSearchEntry,
  getTerminalWindowsPowershellImplementationSearchEntry,
  getTerminalWindowsShellSearchEntry,
  getTerminalWindowsAdministratorSearchEntry
} from './platform/terminal-windows-search'
import { getManageSessionsSearchEntries } from './session-management/manage-sessions-search'
import { getTerminalWindowSearchEntries } from './appearance/terminal-window-search'
import {
  getTerminalScrollSpeedSearchEntry,
  getTerminalThemeSearchEntry,
  getTerminalTypographyLinkSearchEntry
} from './terminal-primary-search'
import {
  getTerminalDefaultShellSearchEntry,
  getTerminalShellArgumentsSearchEntry
} from './terminal-default-shell-search'
import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'

type TerminalAppearanceSearchOptions = {
  showDesktopThemeImports?: boolean
}

export const getTerminalPrimaryAppearanceSearchEntries = createLocalizedCatalog(
  (): SettingsSearchEntry[] => [
    getTerminalThemeSearchEntry(),
    getTerminalTypographyLinkSearchEntry(),
    ...getTerminalCursorSearchEntries()
  ]
)

const getAdvancedAppearanceEntriesWithoutImports = createLocalizedCatalog(
  (): SettingsSearchEntry[] => [
    ...getTerminalTypographySearchEntries(),
    ...getTerminalCursorOpacitySearchEntries(),
    ...getTerminalPaneAppearanceSearchEntries(),
    ...getTerminalThemeTargetSearchEntries(),
    ...getTerminalDarkThemeSearchEntries(),
    ...getTerminalLightThemeSearchEntries(),
    ...getTerminalWindowSearchEntries()
  ]
)

// Compose catalogs because translated titles cannot reliably identify desktop-only entries.
// Claude Code theme sync writes this computer's Claude config, so web clients do not offer it.
const getAdvancedAppearanceEntriesWithImports = createLocalizedCatalog(
  (): SettingsSearchEntry[] => [
    ...getAdvancedAppearanceEntriesWithoutImports(),
    ...getTerminalConfigImportSearchEntries(),
    ...getTerminalWarpImportSearchEntries(),
    ...getTerminalYamlImportSearchEntries(),
    ...getClaudeCodeThemeSyncSearchEntry()
  ]
)

/** Appearance rows inside the page's Advanced disclosure. */
export function getTerminalAdvancedAppearanceSearchEntries(
  options: TerminalAppearanceSearchOptions = {}
): SettingsSearchEntry[] {
  return (options.showDesktopThemeImports ?? true)
    ? getAdvancedAppearanceEntriesWithImports()
    : getAdvancedAppearanceEntriesWithoutImports()
}

export function getTerminalAppearanceSearchEntries(
  options: TerminalAppearanceSearchOptions = {}
): SettingsSearchEntry[] {
  return [
    ...getTerminalPrimaryAppearanceSearchEntries(),
    ...getTerminalAdvancedAppearanceSearchEntries(options)
  ]
}

export function getTerminalPaneSearchEntries(
  platform: {
    isWindows: boolean
    isLocalWindowsHost?: boolean
    isWindowsTerminalHost?: boolean
    isMac: boolean
  },
  t: Translate = translate
): SettingsSearchEntry[] {
  const isLocalWindowsHost = platform.isLocalWindowsHost ?? platform.isWindows
  const showPosixShellSettings = !isLocalWindowsHost
  const showWindowsShellSettings = isLocalWindowsHost || platform.isWindowsTerminalHost === true
  // Mirror visible platform controls so search cannot link to hidden options.
  return [
    getTerminalScrollSpeedSearchEntry(),
    ...(showPosixShellSettings
      ? [getTerminalDefaultShellSearchEntry(t), getTerminalShellArgumentsSearchEntry(t)]
      : []),
    ...(showWindowsShellSettings
      ? [
          getTerminalWindowsShellSearchEntry(showPosixShellSettings),
          ...getTerminalWindowsPowershellImplementationSearchEntry()
        ]
      : []),
    ...getTerminalRenderingSearchEntries(),
    ...getTerminalPaneInteractionSearchEntries(),
    ...getPrimarySelectionPasteSearchEntries(),
    ...(platform.isWindows ? getTerminalWindowsAdministratorSearchEntry() : []),
    ...getTerminalRightClickToPasteSearchEntry(),
    ...getManageSessionsSearchEntries(),
    ...getTerminalAdvancedSearchEntries(),
    ...(platform.isMac
      ? [...getTerminalMacOptionSearchEntries(), ...getTerminalMacYenSearchEntries()]
      : [])
  ]
}
