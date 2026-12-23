import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import { selectTerminalTheme } from '../../../../../../shared/terminal-themes/terminal-theme-selection'
import { DEFAULT_TERMINAL_THEME_DARK } from '../../../../../../shared/terminal-themes/terminal-theme-defaults'
import { usePluginTerminalThemes } from '@/store/plugins/appearance/plugin-themes'
import { getAvailableTerminalThemeOptions } from '@/lib/terminal/appearance/terminal-theme'
import { useTranslate } from '@/i18n/use-translate'
import { getHostSettingUnsupportedNote } from '../../host-scope/use-host-setting'
import { getTerminalThemeSearchEntry } from '../terminal-primary-search'
import { getServerTerminalThemeOptions } from './server-terminal-theme-options'
import { terminalThemeSelectionUpdates } from './terminal-theme-selection-updates'
import { ThemePicker } from './TerminalThemePicker'
import type { ServerTerminalThemes } from './use-server-terminal-themes'

/** The theme terminals show right now: it edits the slot the current light or dark mode paints. */
export function TerminalThemeSetting({
  settings,
  updateSettings,
  systemPrefersDark
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  systemPrefersDark: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const pluginThemes = usePluginTerminalThemes()
  const { useLightVariant, themeName } = selectTerminalTheme(settings, systemPrefersDark)
  return (
    <ThemePicker
      label={getTerminalThemeSearchEntry().title}
      selectedTheme={themeName}
      themeOptions={getAvailableTerminalThemeOptions(settings, pluginThemes, t)}
      onSelectTheme={(theme) =>
        updateSettings(
          terminalThemeSelectionUpdates(
            settings,
            useLightVariant ? 'light' : 'dark',
            theme,
            pluginThemes
          )
        )
      }
    />
  )
}

/** A paired host's theme. Headless hosts paint dark for `system`, so this is their dark theme. */
export function ServerTerminalThemeSetting({
  themes,
  available
}: {
  themes: ServerTerminalThemes
  available: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const { hostLabel, setting, update } = themes
  const selectedTheme =
    setting.state === 'ready' ? setting.value.terminalThemeDark || DEFAULT_TERMINAL_THEME_DARK : ''
  return (
    <ThemePicker
      label={getTerminalThemeSearchEntry().title}
      description={
        !available || setting.state === 'error'
          ? t(
              'components.settings.terminalThemes.serverLoadFailed',
              "Couldn't load terminal themes from {{host}}.",
              { host: hostLabel }
            )
          : setting.state === 'unsupported'
            ? getHostSettingUnsupportedNote(hostLabel, t)
            : t(
                'components.settings.terminalThemes.serverDescription',
                'Terminal themes used by {{host}} for phones and headless terminals.',
                { host: hostLabel }
              )
      }
      selectedTheme={selectedTheme}
      themeOptions={getServerTerminalThemeOptions(selectedTheme, t)}
      disabled={setting.state !== 'ready'}
      onSelectTheme={(terminalThemeDark) => update({ terminalThemeDark })}
    />
  )
}
