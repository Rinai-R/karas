import { useId, useState } from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../ui/select'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { useTranslate } from '@/i18n/use-translate'
import { TerminalCustomShellInput } from './platform/TerminalCustomShellInput'
import { getTerminalDefaultShellSearchEntry } from './terminal-default-shell-search'

const LOGIN_SHELL_VALUE = 'login'
const CUSTOM_SHELL_VALUE = 'custom'
const COMMON_SHELLS = ['zsh', 'bash', 'fish']

type TerminalDefaultShellSettingProps = {
  settings: Pick<GlobalSettings, 'terminalDefaultShell'>
  updateSettings: (updates: Partial<GlobalSettings>) => void
}

export function TerminalDefaultShellSetting({
  settings,
  updateSettings
}: TerminalDefaultShellSettingProps): React.JSX.Element {
  const t = useTranslate()
  const labelId = useId()
  const errorId = useId()
  const configuredShell = settings.terminalDefaultShell?.trim() ?? ''
  // Typing "zsh" or clearing the field must not close the field being typed in.
  const [editingCustom, setEditingCustom] = useState(false)
  const [validationError, setValidationError] = useState<string | null>(null)
  const entry = getTerminalDefaultShellSearchEntry(t)
  const value =
    editingCustom || (configuredShell && !COMMON_SHELLS.includes(configuredShell))
      ? CUSTOM_SHELL_VALUE
      : configuredShell || LOGIN_SHELL_VALUE

  const selectShell = (next: string): void => {
    setValidationError(null)
    if (next === CUSTOM_SHELL_VALUE) {
      setEditingCustom(true)
      if (!configuredShell) {
        updateSettings({
          terminalDefaultShell: window.api.platform?.get?.().shell?.trim() || '/bin/zsh'
        })
      }
      return
    }
    setEditingCustom(false)
    // Arguments belong to the shell they were written for.
    updateSettings({
      terminalDefaultShell: next === LOGIN_SHELL_VALUE ? '' : next,
      terminalDefaultShellArgs: undefined
    })
  }

  const validateShell = async (): Promise<void> => {
    if (!configuredShell.startsWith('/') && !/^[A-Za-z]:[\\/]/.test(configuredShell)) {
      setValidationError(null)
      return
    }
    const exists = await window.api.shell.pathExists(configuredShell)
    setValidationError(
      exists
        ? null
        : t('auto.components.settings.TerminalPane.5a5eac2f44', 'Shell not found: {{value0}}', {
            value0: configuredShell
          })
    )
  }

  return (
    <SearchableSetting {...entry}>
      <SettingsRow
        labelId={labelId}
        label={entry.title}
        description={entry.description}
        control={
          <Select value={value} onValueChange={selectShell}>
            <SelectTrigger size="sm" aria-labelledby={labelId}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent align="end">
              <SelectItem value={LOGIN_SHELL_VALUE}>
                {t('settings.pages.terminal.loginShell', 'Login shell')}
              </SelectItem>
              {COMMON_SHELLS.map((shell) => (
                <SelectItem key={shell} value={shell}>
                  {shell}
                </SelectItem>
              ))}
              <SelectItem value={CUSTOM_SHELL_VALUE}>
                {t('auto.components.settings.TerminalPane.f51cc79784', 'Custom shell')}
              </SelectItem>
            </SelectContent>
          </Select>
        }
      />
      {value === CUSTOM_SHELL_VALUE ? (
        <div className="space-y-1.5 pb-3">
          <TerminalCustomShellInput
            value={settings.terminalDefaultShell ?? ''}
            placeholder={t(
              'auto.components.settings.TerminalPane.c2bf02ce2f',
              'fish, nu, or /bin/zsh'
            )}
            onEdit={(next) => {
              setEditingCustom(true)
              setValidationError(null)
              updateSettings({ terminalDefaultShell: next })
            }}
            onCommit={() => void validateShell()}
            className="w-full"
            aria-label={t(
              'auto.components.settings.TerminalPane.5e06e87730',
              'Custom shell executable'
            )}
            aria-invalid={validationError != null}
            aria-describedby={validationError ? errorId : undefined}
          />
          <p className="text-xs text-muted-foreground">
            {t(
              'auto.components.settings.TerminalPane.59573d0b33',
              'Enter a shell name on PATH or an executable path. Karas starts it as a login shell.'
            )}
          </p>
          {validationError ? (
            <p id={errorId} role="alert" className="text-xs text-destructive">
              {validationError}
              {t(
                'settings.pages.terminal.shellNotFoundHint',
                '. Switch to Login shell or choose an executable on this host.'
              )}
            </p>
          ) : null}
        </div>
      ) : null}
    </SearchableSetting>
  )
}
