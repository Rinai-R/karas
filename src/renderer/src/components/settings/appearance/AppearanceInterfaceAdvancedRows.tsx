import type React from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { useTranslate } from '@/i18n/use-translate'
import { useShortcutKeyComboDetails } from '@/lib/keyboard/useShortcutLabel'
import { SettingsRow, SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { SettingsSearchableSelect } from '../form-controls/SettingsSearchableSelect'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { CustomAppIconSetting } from './AppIconSelector'
import { ShortcutHintList } from './AppearanceShortcutHintList'
import {
  APPEARANCE_EDITOR_THEME_SETTING_ID,
  getCodeEditorThemeEntries,
  getZoomEntries
} from './appearance-search'
import { getMenuBarIconEntries, getSystemTrayEntries } from './appearance-system-presence-search'
import {
  getPluginIconThemeSearchEntry,
  getThemeSlotSearchEntries
} from './appearance-theme-slot-search'
import { AppearanceThemeSlotSelect, CodeEditorThemeSelect } from './themes/AppearanceThemeControl'
import { UIZoomControl } from './UIZoomControl'
import type { AppIconChoice } from './use-app-icon-choice'
import { useIconThemePickerLabels } from './use-appearance-picker-labels'

type AppearanceInterfaceAdvancedRowsProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  appIcon: AppIconChoice
  isDesktopMac: boolean
  supportsSystemTray: boolean
  systemPrefersDark: boolean
}

export function AppearanceInterfaceAdvancedRows({
  settings,
  updateSettings,
  appIcon,
  isDesktopMac,
  supportsSystemTray,
  systemPrefersDark
}: AppearanceInterfaceAdvancedRowsProps): React.JSX.Element {
  const t = useTranslate()
  const zoomInKeyCombos = useShortcutKeyComboDetails('zoom.in')
  const zoomOutKeyCombos = useShortcutKeyComboDetails('zoom.out')
  // Empty in paired browsers, where UI zoom is desktop-only.
  const zoomEntry = getZoomEntries()[0]
  const zoomLabel = t('auto.components.settings.AppearancePane.173edfb768', 'UI zoom')
  const trayEntry = getSystemTrayEntries({ showSystemTray: supportsSystemTray })[0]
  const trayLabel = t(
    'auto.components.settings.AppearancePane.95a5581f66',
    'Minimize to tray on close'
  )
  const menuBarEntry = getMenuBarIconEntries({ showMenuBarIcon: isDesktopMac })[0]
  const menuBarLabel = t('settings.appearance.menuBarIcon.026624e2ec', 'Show menu bar icon')

  return (
    <>
      <ThemeSlotRows
        settings={settings}
        updateSettings={updateSettings}
        systemPrefersDark={systemPrefersDark}
      />
      <PluginIconThemeRow settings={settings} updateSettings={updateSettings} />
      {isWebClientLocation() ? null : <CustomAppIconSetting choice={appIcon} />}

      {zoomEntry ? (
        <SearchableSetting
          title={zoomLabel}
          description={zoomEntry.description}
          keywords={zoomEntry.keywords}
        >
          <SettingsRow
            label={zoomLabel}
            // Explain the shortcut and terminal exception; the zoom buttons already explain scaling.
            description={
              <>
                <ShortcutHintList combos={zoomInKeyCombos} /> /{' '}
                <ShortcutHintList combos={zoomOutKeyCombos} />{' '}
                {t(
                  'auto.components.settings.AppearancePane.ef89200c1f',
                  'when not in a terminal pane.'
                )}
              </>
            }
            control={<UIZoomControl />}
          />
        </SearchableSetting>
      ) : null}

      {trayEntry ? (
        <SearchableSetting
          title={trayLabel}
          description={trayEntry.description}
          keywords={trayEntry.keywords}
        >
          <SettingsSwitchRow
            label={trayLabel}
            // Explain the non-obvious platform restriction and keep-running consequence.
            description={t(
              'auto.components.settings.AppearancePane.b707773a0d',
              'When enabled, closing the window keeps Karas running in the system tray instead of quitting. On Linux, if a system tray host cannot be confirmed, the window is minimized instead.'
            )}
            checked={settings.minimizeToTrayOnClose === true}
            onChange={() =>
              updateSettings({ minimizeToTrayOnClose: !settings.minimizeToTrayOnClose })
            }
          />
        </SearchableSetting>
      ) : null}

      {menuBarEntry ? (
        <SearchableSetting
          title={menuBarLabel}
          description={menuBarEntry.description}
          keywords={menuBarEntry.keywords}
        >
          <SettingsSwitchRow
            label={menuBarLabel}
            // Hiding the status item preserves Dock activation and close-keeps-running behavior.
            description={t(
              'settings.appearance.menuBarIcon.description',
              'Keep a Karas shortcut and activity indicator in the macOS menu bar.'
            )}
            checked={settings.showMenuBarIcon !== false}
            onChange={() => updateSettings({ showMenuBarIcon: settings.showMenuBarIcon === false })}
          />
        </SearchableSetting>
      ) : null}
    </>
  )
}

type ThemeRowProps = Pick<AppearanceInterfaceAdvancedRowsProps, 'settings' | 'updateSettings'>

function ThemeSlotRows({
  settings,
  updateSettings,
  systemPrefersDark
}: ThemeRowProps & { systemPrefersDark: boolean }): React.JSX.Element {
  const t = useTranslate()
  const slotEntries = getThemeSlotSearchEntries()
  const editorThemeEntry = getCodeEditorThemeEntries()[0]
  const activeBase =
    settings.theme === 'dark' || (settings.theme === 'system' && systemPrefersDark)
      ? 'dark'
      : 'light'
  const slots = [
    {
      base: 'light' as const,
      title: t('auto.components.settings.AppearanceInterfaceSection.lightTheme', 'Light theme'),
      editorTitle: t('settings.appearance.editorTheme.light', 'Light editor theme'),
      editorDescription: t(
        'settings.appearance.editorTheme.lightDescription',
        'Code editor, diff and notebook colors while the app is light.'
      )
    },
    {
      base: 'dark' as const,
      title: t('auto.components.settings.AppearanceInterfaceSection.darkTheme', 'Dark theme'),
      editorTitle: t('settings.appearance.editorTheme.dark', 'Dark editor theme'),
      editorDescription: t(
        'settings.appearance.editorTheme.darkDescription',
        'Code editor, diff and notebook colors while the app is dark.'
      )
    }
  ]
  return (
    <>
      {slots.map(({ base, title }) => (
        <SearchableSetting
          key={base}
          title={title}
          description={slotEntries[base].description}
          keywords={slotEntries[base].keywords}
        >
          <SettingsRow
            label={title}
            control={
              <AppearanceThemeSlotSelect
                base={base}
                label={title}
                settings={settings}
                updateSettings={updateSettings}
              />
            }
          />
        </SearchableSetting>
      ))}
      {slots.map(({ base, editorTitle, editorDescription }) => (
        <SearchableSetting
          key={base}
          id={base === activeBase ? APPEARANCE_EDITOR_THEME_SETTING_ID : undefined}
          title={editorTitle}
          description={editorThemeEntry?.description}
          keywords={editorThemeEntry?.keywords ?? []}
        >
          <SettingsRow
            label={editorTitle}
            description={editorDescription}
            control={
              <CodeEditorThemeSelect
                base={base}
                label={editorTitle}
                settings={settings}
                updateSettings={updateSettings}
              />
            }
          />
        </SearchableSetting>
      ))}
    </>
  )
}

function PluginIconThemeRow({ settings, updateSettings }: ThemeRowProps): React.JSX.Element | null {
  const t = useTranslate()
  const { themes, builtIn, labels } = useIconThemePickerLabels()
  const entry = getPluginIconThemeSearchEntry()
  if (themes.length === 0) {
    return null
  }
  const title = t(
    'auto.components.settings.AppearanceInterfaceSection.pluginIconTheme.title',
    'Icon theme'
  )
  return (
    <SearchableSetting title={title} description={entry.description} keywords={entry.keywords}>
      <SettingsRow
        label={title}
        control={
          <SettingsSearchableSelect
            compact
            ariaLabel={title}
            value={themes.find((theme) => theme.id === settings.pluginIconTheme)?.id ?? 'built-in'}
            onValueChange={(value) =>
              updateSettings({
                pluginIconTheme: themes.find((theme) => theme.id === value)?.id ?? null
              })
            }
            searchPlaceholder={t(
              'auto.components.settings.AppearanceInterfaceSection.pluginIconTheme.search',
              'Search icon themes…'
            )}
            groups={[
              {
                key: 'icon-themes',
                options: [
                  { value: 'built-in', label: builtIn },
                  ...themes.map((theme) => ({
                    value: theme.id,
                    label: labels.get(theme.id) ?? theme.label
                  }))
                ]
              }
            ]}
          />
        }
      />
    </SearchableSetting>
  )
}
