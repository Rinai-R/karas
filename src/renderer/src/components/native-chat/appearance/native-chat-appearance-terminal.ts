import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { resolveConfiguredTerminalColors } from '../../../../../shared/terminal-themes/terminal-theme-selection'
import { isTerminalBackgroundLight } from '../../../../../shared/terminal-themes/terminal-title-contrast'

export type ResolvedTerminalChatPalette = {
  background: string
  foreground: string
  light: boolean
}

export function resolveTerminalChatPalette(
  settings: Partial<GlobalSettings> | null | undefined,
  systemPrefersDark: boolean,
  matching: boolean,
  fallbackLight: boolean
): ResolvedTerminalChatPalette {
  const colors = resolveConfiguredTerminalColors(
    {
      theme: settings?.theme ?? 'dark',
      terminalThemeDark: settings?.terminalThemeDark ?? '',
      terminalThemeLight: settings?.terminalThemeLight ?? '',
      terminalUseSeparateLightTheme: settings?.terminalUseSeparateLightTheme ?? false,
      terminalCustomThemes: settings?.terminalCustomThemes,
      terminalPluginPalettes: settings?.terminalPluginPalettes,
      pluginSystemEnabled: settings?.pluginSystemEnabled,
      disabledPlugins: settings?.disabledPlugins,
      terminalColorOverrides: settings?.terminalColorOverrides,
      terminalColorOverridesLight: settings?.terminalColorOverridesLight
    },
    systemPrefersDark
  )
  const readable = Boolean(colors.background && colors.foreground)
  const background = readable ? colors.background! : '#000000'
  const foreground = readable ? colors.foreground! : '#fafafa'
  // Why also for the app theme: Match Terminal can paint the mode the setting doesn't ask for;
  // an unreadable palette keeps the requested mode, as the app does.
  const light = readable || matching ? isTerminalBackgroundLight(background) : fallbackLight
  return { background, foreground, light }
}
