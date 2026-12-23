import { useState } from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { Textarea } from '../../ui/textarea'
import { SettingsRow, SettingsSegmentedControl } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { useTranslate } from '@/i18n/use-translate'
import { getTerminalShellArgumentsSearchEntry } from './terminal-default-shell-search'

function parseShellArgLines(text: string): string[] {
  return text.split('\n').filter((argument) => argument.length > 0)
}

export function TerminalShellArgumentsSetting({
  settings,
  updateSettings
}: {
  settings: Pick<GlobalSettings, 'terminalDefaultShell' | 'terminalDefaultShellArgs'>
  updateSettings: (updates: Partial<GlobalSettings>) => void
}): React.JSX.Element {
  const t = useTranslate()
  const entry = getTerminalShellArgumentsSearchEntry(t)
  // Only a configured shell takes arguments; the login shell always starts with -l.
  const configurable = Boolean(settings.terminalDefaultShell?.trim())
  const mode =
    configurable && settings.terminalDefaultShellArgs !== undefined ? 'custom' : 'default'
  // Why: the textarea owns the raw text; rendering it from the parsed list would drop the blank line Enter just added.
  const [text, setText] = useState((settings.terminalDefaultShellArgs ?? []).join('\n'))

  return (
    <SearchableSetting {...entry}>
      <SettingsRow
        label={entry.title}
        description={
          mode === 'default'
            ? t(
                'auto.components.settings.TerminalPane.884a006065',
                'Starts the shell as a login shell with -l.'
              )
            : entry.description
        }
        control={
          <SettingsSegmentedControl
            size="sm"
            ariaLabel={t('auto.components.settings.TerminalPane.5ffc4777b6', 'Shell argument mode')}
            value={mode}
            onChange={(next) =>
              updateSettings({
                terminalDefaultShellArgs: next === 'default' ? undefined : parseShellArgLines(text)
              })
            }
            options={[
              {
                value: 'default',
                label: t('auto.components.settings.TerminalPane.7bd83fc1d0', '-l (default)')
              },
              {
                value: 'custom',
                label: t('auto.components.settings.TerminalPane.48b91a3ed2', 'Custom args'),
                disabled: !configurable
              }
            ]}
          />
        }
      />
      {mode === 'custom' ? (
        <div className="pb-3">
          <Textarea
            value={text}
            onChange={(event) => {
              setText(event.target.value)
              updateSettings({ terminalDefaultShellArgs: parseShellArgLines(event.target.value) })
            }}
            placeholder={t(
              'auto.components.settings.TerminalPane.f58cb71f53',
              '--rcfile\n/path/to/rcfile'
            )}
            className="min-h-20"
            spellCheck={false}
            aria-label={t(
              'auto.components.settings.TerminalPane.8dbe0bc942',
              'Shell arguments, one per line'
            )}
          />
        </div>
      ) : null}
    </SearchableSetting>
  )
}
