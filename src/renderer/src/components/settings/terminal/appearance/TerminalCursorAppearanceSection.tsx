import { NumberField } from '../../form-controls/SettingsFormControls'
import { SearchableSetting } from '../../section-layout/SearchableSetting'
import { searchKeywords } from '../../search/settings-search-keywords'
import { SettingsGroupSubsection } from '../../section-layout/SettingsGroup'
import { clampNumber } from '@/lib/terminal/appearance/terminal-theme'
import { useTranslate } from '@/i18n/use-translate'
import type { GlobalSettings } from '../../../../../../shared/settings/global-settings-types'

type TerminalCursorAppearanceSectionProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
}

export function TerminalCursorAppearanceSection({
  settings,
  updateSettings
}: TerminalCursorAppearanceSectionProps): React.JSX.Element {
  const t = useTranslate()
  return (
    <SettingsGroupSubsection
      title={t('auto.components.settings.TerminalAppearanceSection.abcb4dd019', 'Terminal Cursor')}
    >
      <SearchableSetting
        title={t('auto.components.settings.TerminalAppearanceSection.55c3f22e7c', 'Cursor opacity')}
        description={t(
          'auto.components.settings.TerminalAppearanceSection.04cdf85dec',
          'Opacity of the terminal cursor.'
        )}
        keywords={searchKeywords(
          [
            { key: 'auto.components.settings.terminal.search.f66a7cf715', fallback: 'terminal' },
            { key: 'auto.components.settings.terminal.search.6eaf7ee0e4', fallback: 'cursor' },
            { key: 'auto.components.settings.terminal.search.46d99ef4bb', fallback: 'opacity' },
            {
              key: 'auto.components.settings.terminal.search.4f7f8f28ca',
              fallback: 'transparency'
            }
          ],
          t
        )}
      >
        <NumberField
          label={t(
            'auto.components.settings.TerminalAppearanceSection.55c3f22e7c',
            'Cursor opacity'
          )}
          description=""
          value={settings.terminalCursorOpacity ?? 1}
          defaultValue={1}
          min={0}
          max={1}
          step={0.05}
          suffix="0-1"
          onChange={(value) =>
            updateSettings({
              terminalCursorOpacity: clampNumber(value, 0, 1)
            })
          }
        />
      </SearchableSetting>
    </SettingsGroupSubsection>
  )
}
