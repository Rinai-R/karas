import type { SettingsSearchEntry } from '../../search/settings-search'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'
import { WINDOWS_GIT_BASH_SHELL } from '../../../../../../shared/shell/launch/windows-terminal-shell'
import { SettingsRow, SettingsSegmentedControl } from '../../form-controls/SettingsFormControls'
import { SearchableSetting } from '../../section-layout/SearchableSetting'
import { useTranslate } from '@/i18n/use-translate'
import { ShellIcon } from '../../../terminal/shells/ShellIcon'

type TerminalWindowsShellSectionProps = {
  entry: SettingsSearchEntry
  updateSettings: (updates: Partial<GlobalSettings>) => void
  windowsShell: string
  usesPwsh: boolean
  gitBashAvailable: boolean
}

function windowsShellLabel(shell: string, label: string): React.JSX.Element {
  return (
    <span className="inline-flex items-center justify-center gap-1.5 whitespace-nowrap">
      <ShellIcon shell={shell} size={12} />
      <span>{label}</span>
    </span>
  )
}

export function TerminalWindowsShellSection({
  entry,
  updateSettings,
  windowsShell,
  usesPwsh,
  gitBashAvailable
}: TerminalWindowsShellSectionProps): React.JSX.Element {
  const t = useTranslate()
  const powerShell = t('auto.components.settings.TerminalPane.eb7fc4d98a', 'PowerShell')
  const powerShellLabel = usesPwsh ? `${powerShell} (pwsh)` : powerShell
  const showGitBashOption = gitBashAvailable || windowsShell === WINDOWS_GIT_BASH_SHELL
  // New WSL choices need a distro; retain only existing WSL defaults here.
  const showWslOption = windowsShell === 'wsl.exe'

  return (
    <SearchableSetting {...entry} className="@container">
      <SettingsRow
        className="flex-col items-stretch @lg:flex-row @lg:items-center"
        label={entry.title}
        description={t('settings.pages.terminal.shellDescription', 'Applies to new terminals.')}
        control={
          <SettingsSegmentedControl
            size="sm"
            equalWidth
            wrap
            ariaLabel={entry.title}
            value={windowsShell}
            onChange={(value) => updateSettings({ terminalWindowsShell: value })}
            options={[
              {
                value: 'powershell.exe',
                label: windowsShellLabel('powershell.exe', powerShellLabel),
                ariaLabel: powerShellLabel
              },
              {
                value: 'cmd.exe',
                label: windowsShellLabel(
                  'cmd.exe',
                  t('auto.components.settings.TerminalPane.0f1b8669e6', 'Command Prompt')
                ),
                ariaLabel: t('auto.components.settings.TerminalPane.0f1b8669e6', 'Command Prompt')
              },
              ...(showGitBashOption
                ? [
                    {
                      value: WINDOWS_GIT_BASH_SHELL,
                      label: windowsShellLabel(
                        WINDOWS_GIT_BASH_SHELL,
                        t('auto.components.settings.TerminalPane.f61ac77f16', 'Git Bash')
                      ),
                      ariaLabel: t('auto.components.settings.TerminalPane.f61ac77f16', 'Git Bash'),
                      disabled: !gitBashAvailable
                    }
                  ]
                : []),
              ...(showWslOption
                ? [
                    {
                      value: 'wsl.exe',
                      label: windowsShellLabel(
                        'wsl.exe',
                        t('auto.components.settings.TerminalPane.b637dd57a7', 'WSL')
                      ),
                      ariaLabel: t('auto.components.settings.TerminalPane.b637dd57a7', 'WSL'),
                      disabled: true
                    }
                  ]
                : [])
            ]}
          />
        }
      />
    </SearchableSetting>
  )
}
