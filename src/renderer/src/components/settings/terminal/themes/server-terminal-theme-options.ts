import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import {
  getAvailableTerminalThemeOptions,
  type TerminalThemeOption
} from '@/lib/terminal/appearance/terminal-theme'
import type { Translate } from '@/i18n/use-translate'

const EMPTY_SERVER_THEME_LOOKUP: Pick<
  GlobalSettings,
  'terminalCustomThemes' | 'terminalPluginPalettes'
> = {
  terminalCustomThemes: [],
  terminalPluginPalettes: []
}

/** Built-in themes, plus the host's saved ID when it is a custom, plugin or newer one, so it isn't clobbered. */
export function getServerTerminalThemeOptions(
  selectedTheme: string,
  t: Translate
): TerminalThemeOption[] {
  const builtIn = getAvailableTerminalThemeOptions(EMPTY_SERVER_THEME_LOOKUP, [], t)
  return !selectedTheme || builtIn.some((option) => option.value === selectedTheme)
    ? builtIn
    : [
        { value: selectedTheme, label: selectedTheme, group: 'built-in', previewTheme: null },
        ...builtIn
      ]
}
