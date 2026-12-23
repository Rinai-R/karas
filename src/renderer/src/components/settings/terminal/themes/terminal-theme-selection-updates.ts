import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import {
  hasTerminalColorOverrides,
  TERMINAL_COLOR_OVERRIDES_SETTING,
  type TerminalThemeSlot
} from '../../../../../../shared/terminal-themes/terminal-color-overrides'
import type { PluginTerminalThemeRegistration } from '../../../../../../shared/plugins/artifacts/plugin-terminal-theme-artifact'
import { withTerminalPluginPalettes } from '@/lib/terminal/themes/terminal-plugin-palettes'

/** A picked theme replaces its slot's color overrides, or they would mask it. */
export function terminalThemeSelectionUpdates(
  settings: GlobalSettings,
  slot: TerminalThemeSlot,
  theme: string,
  pluginThemes: readonly PluginTerminalThemeRegistration[]
): Partial<GlobalSettings> {
  return withTerminalPluginPalettes(
    settings,
    {
      [slot === 'light' ? 'terminalThemeLight' : 'terminalThemeDark']: theme,
      ...(hasTerminalColorOverrides(settings, slot)
        ? { [TERMINAL_COLOR_OVERRIDES_SETTING[slot]]: undefined }
        : {})
    },
    pluginThemes
  )
}
