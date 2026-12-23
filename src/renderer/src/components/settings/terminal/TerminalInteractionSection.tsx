import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { ScrollSpeedRow } from './TerminalScrollSpeedSlider'
import {
  getTerminalFastScrollSpeedSearchEntry,
  getTerminalTuiScrollSpeedSearchEntry
} from './terminal-primary-search'
import { TerminalPredictiveEchoSetting } from './TerminalPredictiveEchoSetting'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { PrimarySelectionPasteSetting } from '../input/PrimarySelectionPasteSetting'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { matchesSettingsSearch } from '../search/settings-search'
import { searchKeywords } from '../search/settings-search-keywords'
import { getTerminalScrollOnUserInputSearchEntry } from './appearance/terminal-pane-appearance-search'
import { getTerminalRightClickToPasteSearchEntry } from './platform/terminal-windows-search'
import { getTerminalClipboardSearchEntries } from './terminal-clipboard-search'
import { OSC52_CLIPBOARD_SETTING_ID } from '../../terminal-pane/clipboard/osc52-clipboard-setting-anchor'
import { isMacPlatform } from '../../terminal-pane/links/terminal-link-open-hints'
import { useTranslate } from '@/i18n/use-translate'
import {
  DEFAULT_TERMINAL_FAST_SCROLL_SENSITIVITY,
  normalizeTerminalFastScrollSensitivity,
  resolveTerminalScrollOnUserInput
} from '@/lib/pane-manager/pane-terminal-options'
import {
  TERMINAL_TUI_MOUSE_WHEEL_MULTIPLIER,
  normalizeTerminalTuiMouseWheelMultiplier
} from '@/lib/pane-manager/terminal-input/pane-terminal-tui-wheel-reports'
import { SettingsGroupSubsection } from '../section-layout/SettingsGroup'

type TerminalInteractionSectionProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  searchQuery: string
}

export function TerminalInteractionSection({
  settings,
  updateSettings,
  searchQuery
}: TerminalInteractionSectionProps): React.JSX.Element {
  const t = useTranslate()
  const rightClickToPasteEntries = getTerminalRightClickToPasteSearchEntry()
  const fastScrollEntry = getTerminalFastScrollSpeedSearchEntry()
  const tuiScrollEntry = getTerminalTuiScrollSpeedSearchEntry()
  const [copyOnSelectEntry, osc52Entry, trimGutterEntry] = getTerminalClipboardSearchEntries()
  // Context-menu escape always uses Control; call it Control-click on macOS and Ctrl+right-click elsewhere.
  const isMac = isMacPlatform()
  const rightClickPasteDescription = isMac
    ? t(
        'auto.components.settings.TerminalInteractionSection.567633ff50',
        'Right-click pastes the clipboard into the terminal. Control-click to open the context menu.'
      )
    : t(
        'auto.components.settings.TerminalPane.af0c3b6e39',
        'Right-click pastes the clipboard into the terminal. Use Ctrl+right-click to open the context menu.'
      )
  const rightClickPasteSwitchDescription = isMac
    ? t(
        'auto.components.settings.TerminalInteractionSection.c64497148a',
        'Right-click pastes the clipboard. Control-click opens the context menu.'
      )
    : t(
        'auto.components.settings.TerminalPane.16753eea48',
        'Right-click pastes the clipboard. Ctrl+right-click opens the context menu.'
      )
  return (
    <SettingsGroupSubsection
      title={t('auto.components.settings.TerminalPane.82e19f00f0', 'Terminal interaction')}
    >
      <SearchableSetting {...fastScrollEntry}>
        <ScrollSpeedRow
          label={fastScrollEntry.title}
          description={fastScrollEntry.description}
          value={normalizeTerminalFastScrollSensitivity(settings.terminalFastScrollSensitivity)}
          defaultValue={DEFAULT_TERMINAL_FAST_SCROLL_SENSITIVITY}
          min={1}
          max={10}
          step={0.5}
          onChange={(value) =>
            updateSettings({
              terminalFastScrollSensitivity: normalizeTerminalFastScrollSensitivity(value)
            })
          }
        />
      </SearchableSetting>

      <SearchableSetting {...tuiScrollEntry}>
        <ScrollSpeedRow
          label={tuiScrollEntry.title}
          description={tuiScrollEntry.description}
          value={normalizeTerminalTuiMouseWheelMultiplier(settings.terminalTuiScrollSensitivity)}
          defaultValue={TERMINAL_TUI_MOUSE_WHEEL_MULTIPLIER}
          min={1}
          max={10}
          step={1}
          onChange={(value) =>
            updateSettings({
              terminalTuiScrollSensitivity: normalizeTerminalTuiMouseWheelMultiplier(value)
            })
          }
        />
      </SearchableSetting>

      <SearchableSetting {...getTerminalScrollOnUserInputSearchEntry()[0]}>
        <SettingsSwitchRow
          label={t(
            'components.settings.TerminalInteraction.4c690cdfc3',
            'Scroll to bottom on input'
          )}
          description={t(
            'components.settings.TerminalInteraction.scrollOnUserInputDescription',
            'Typing or pasting while scrolled up jumps to the latest output. Turn off to keep your place.'
          )}
          checked={resolveTerminalScrollOnUserInput(settings.terminalScrollOnUserInput)}
          onChange={() =>
            updateSettings({
              terminalScrollOnUserInput: !resolveTerminalScrollOnUserInput(
                settings.terminalScrollOnUserInput
              )
            })
          }
        />
      </SearchableSetting>

      <PrimarySelectionPasteSetting settings={settings} updateSettings={updateSettings} />

      {matchesSettingsSearch(searchQuery, rightClickToPasteEntries) ? (
        <SearchableSetting
          title={t('auto.components.settings.TerminalPane.9c178cf8aa', 'Right-click to paste')}
          description={rightClickPasteDescription}
          keywords={rightClickToPasteEntries[0]?.keywords}
        >
          <SettingsSwitchRow
            label={t('auto.components.settings.TerminalPane.9c178cf8aa', 'Right-click to paste')}
            description={rightClickPasteSwitchDescription}
            checked={settings.terminalRightClickToPaste}
            onChange={() =>
              updateSettings({
                terminalRightClickToPaste: !settings.terminalRightClickToPaste
              })
            }
          />
        </SearchableSetting>
      ) : null}

      <SearchableSetting
        title={t('auto.components.settings.TerminalPane.8c07bc4d7a', 'Focus follows mouse')}
        description={t(
          'auto.components.settings.TerminalPane.9129b7e805',
          'Hovering a terminal pane activates it without needing to click.'
        )}
        keywords={searchKeywords(
          [
            { key: 'auto.components.settings.terminal.search.f5d1e3d472', fallback: 'focus' },
            { key: 'auto.components.settings.terminal.search.b5116e7b12', fallback: 'follows' },
            { key: 'auto.components.settings.terminal.search.ea364ce6e4', fallback: 'mouse' },
            { key: 'auto.components.settings.terminal.search.d1fa00a9cb', fallback: 'hover' },
            {
              key: 'auto.components.settings.terminal.search.846a7a1204',
              fallback: 'pane',
              aliases: ['ghostty']
            },
            { key: 'auto.components.settings.terminal.search.f036794286', fallback: 'active' }
          ],
          t
        )}
      >
        <SettingsSwitchRow
          label={t('auto.components.settings.TerminalPane.8c07bc4d7a', 'Focus follows mouse')}
          description={t(
            'auto.components.settings.TerminalPane.9129b7e805',
            'Hovering a terminal pane activates it without needing to click.'
          )}
          checked={settings.terminalFocusFollowsMouse}
          onChange={() =>
            updateSettings({
              terminalFocusFollowsMouse: !settings.terminalFocusFollowsMouse
            })
          }
        />
      </SearchableSetting>

      <SearchableSetting
        title={t('auto.components.settings.TerminalPane.8f3e7bc91f', 'Copy on select')}
        description={t(
          'components.settings.TerminalInteraction.copyOnSelectDescription',
          'Automatically copy text you select in a terminal or chat to the clipboard.'
        )}
        keywords={copyOnSelectEntry?.keywords}
      >
        <SettingsSwitchRow
          label={t('auto.components.settings.TerminalPane.8f3e7bc91f', 'Copy on select')}
          description={t(
            'components.settings.TerminalInteraction.copyOnSelectDescription',
            'Automatically copy text you select in a terminal or chat to the clipboard.'
          )}
          checked={settings.terminalClipboardOnSelect}
          onChange={() =>
            updateSettings({
              terminalClipboardOnSelect: !settings.terminalClipboardOnSelect
            })
          }
        />
      </SearchableSetting>

      <SearchableSetting
        title={t('components.settings.TerminalInteraction.4ed43d5060', 'Trim gutter on copy')}
        description={t(
          'components.settings.TerminalInteraction.copyTrimsGutterDescription',
          'Drop the left gutter agent output is painted behind, so copied text is not indented. Only the indent every selected line shares is removed.'
        )}
        keywords={trimGutterEntry?.keywords}
      >
        <SettingsSwitchRow
          label={t('components.settings.TerminalInteraction.4ed43d5060', 'Trim gutter on copy')}
          description={t(
            'components.settings.TerminalInteraction.copyTrimsGutterDescription',
            'Drop the left gutter agent output is painted behind, so copied text is not indented. Only the indent every selected line shares is removed.'
          )}
          checked={settings.terminalCopyTrimsGutter}
          onChange={() =>
            updateSettings({
              terminalCopyTrimsGutter: !settings.terminalCopyTrimsGutter
            })
          }
        />
      </SearchableSetting>

      <SearchableSetting
        id={OSC52_CLIPBOARD_SETTING_ID}
        title={t(
          'auto.components.settings.TerminalPane.d54811df09',
          'Allow TUI clipboard writes (OSC 52)'
        )}
        description={t(
          'auto.components.settings.TerminalPane.69c64a479c',
          'Let Zellij, tmux, Neovim, fzf, and Grok copy to the system clipboard over the PTY (including over SSH).'
        )}
        keywords={osc52Entry?.keywords}
      >
        <SettingsSwitchRow
          label={t(
            'auto.components.settings.TerminalPane.d54811df09',
            'Allow TUI clipboard writes (OSC 52)'
          )}
          description={t(
            'auto.components.settings.TerminalPane.6e6480a7df',
            'Let programs in the terminal (Zellij, tmux, Neovim, fzf, Grok, SSH) copy to your system clipboard.'
          )}
          checked={settings.terminalAllowOsc52Clipboard}
          onChange={() =>
            updateSettings({
              terminalAllowOsc52Clipboard: !settings.terminalAllowOsc52Clipboard
            })
          }
        />
      </SearchableSetting>

      <TerminalPredictiveEchoSetting settings={settings} updateSettings={updateSettings} />
    </SettingsGroupSubsection>
  )
}
