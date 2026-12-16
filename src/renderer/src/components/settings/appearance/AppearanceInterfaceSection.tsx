import type React from 'react'

import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { normalizeAppIconId } from '../../../../../shared/app-lifecycle/identity/app-icon'
import { UIZoomControl } from './UIZoomControl'
import { AppIconSelector } from './AppIconSelector'
import { getAppIconEntries } from './appearance-app-icon-search'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { SettingsSearchableSelect } from '../form-controls/SettingsSearchableSelect'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { useShortcutKeyComboDetails } from '@/lib/keyboard/useShortcutLabel'
import { ShortcutHintList } from './AppearanceShortcutHintList'
import { AppFontFamilyControl } from './fonts/AppFontFamilyControl'
import { SettingsRow, SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import {
  APPEARANCE_EDITOR_THEME_SETTING_ID,
  getCodeEditorThemeEntries,
  getThemeEntries,
  getTitlebarEntries,
  getTypographyEntries,
  getZoomEntries
} from './appearance-search'
import { getMenuBarIconEntries, getSystemTrayEntries } from './appearance-system-presence-search'
import { SHOW_UI_LANGUAGE_SETTING } from '@/i18n/supported-languages'
import { useTranslate } from '@/i18n/use-translate'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../search/settings-search'
import {
  getPluginIconThemeSearchEntry,
  getThemeSlotSearchEntries
} from './appearance-theme-slot-search'
import {
  AppearanceThemeControl,
  AppearanceThemeSlotSelect,
  CodeEditorThemeSelect
} from './themes/AppearanceThemeControl'
import { useIconThemePickerLabels } from './use-appearance-picker-labels'
import { AppearanceLanguageSetting } from './AppearanceLanguageSetting'

type AppearanceInterfaceSectionProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  applyTheme: (theme: 'system' | 'dark' | 'light') => void
  fontSuggestions: string[]
  isDesktopMac: boolean
  supportsSystemTray: boolean
  systemPrefersDark?: boolean
  onRequestFontSuggestions?: () => void
  forceVisiblePrimary?: boolean
}

export function AppearanceInterfaceSection({
  settings,
  updateSettings,
  applyTheme,
  fontSuggestions,
  isDesktopMac,
  supportsSystemTray,
  systemPrefersDark = false,
  onRequestFontSuggestions,
  forceVisiblePrimary = false
}: AppearanceInterfaceSectionProps): React.JSX.Element {
  const t = useTranslate()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const iconThemes = useIconThemePickerLabels()
  const pluginIconThemes = iconThemes.themes
  const themeSlots = [
    {
      base: 'light' as const,
      title: t('auto.components.settings.AppearanceInterfaceSection.lightTheme', 'Light theme')
    },
    {
      base: 'dark' as const,
      title: t('auto.components.settings.AppearanceInterfaceSection.darkTheme', 'Dark theme')
    }
  ]
  const editorThemeEntry = getCodeEditorThemeEntries()[0]
  const editorThemeSlots = [
    {
      base: 'light' as const,
      title: t('settings.appearance.editorTheme.light', 'Light editor theme'),
      description: t(
        'settings.appearance.editorTheme.lightDescription',
        'Code editor, diff and notebook colors while the app is light.'
      )
    },
    {
      base: 'dark' as const,
      title: t('settings.appearance.editorTheme.dark', 'Dark editor theme'),
      description: t(
        'settings.appearance.editorTheme.darkDescription',
        'Code editor, diff and notebook colors while the app is dark.'
      )
    }
  ]
  const iconThemeTitle = t(
    'auto.components.settings.AppearanceInterfaceSection.pluginIconTheme.title',
    'Icon theme'
  )
  const isSearching = normalizeSettingsSearchQuery(searchQuery).length > 0
  const zoomInKeyCombos = useShortcutKeyComboDetails('zoom.in')
  const zoomOutKeyCombos = useShortcutKeyComboDetails('zoom.out')
  const menuBarIconEntry = getMenuBarIconEntries({ showMenuBarIcon: true })[0]
  const systemTrayEntry = getSystemTrayEntries({ showSystemTray: true })[0]
  const themeEntry = getThemeEntries()[0]
  const themeSlotEntries = getThemeSlotSearchEntries()
  const pluginIconThemeEntry = getPluginIconThemeSearchEntry()
  const themeLabel = t('auto.components.settings.AppearancePane.932ff1fbff', 'Theme')
  const titlebarEntry = getTitlebarEntries()[0]
  const typographyEntry = getTypographyEntries()[0]
  const zoomEntry = getZoomEntries()[0]
  const activeBase: 'dark' | 'light' =
    settings.theme === 'dark' || (settings.theme === 'system' && systemPrefersDark)
      ? 'dark'
      : 'light'
  const inactiveBase: 'dark' | 'light' = activeBase === 'dark' ? 'light' : 'dark'
  const activeThemeSlot = themeSlots.find((slot) => slot.base === activeBase) ?? themeSlots[0]
  const inactiveThemeSlot = themeSlots.find((slot) => slot.base === inactiveBase) ?? themeSlots[1]
  const activeEditorSlot =
    editorThemeSlots.find((slot) => slot.base === activeBase) ?? editorThemeSlots[0]
  const inactiveEditorSlot =
    editorThemeSlots.find((slot) => slot.base === inactiveBase) ?? editorThemeSlots[1]
  const appIconEntries = getAppIconEntries()
  const advancedEntries = [
    themeSlotEntries[inactiveBase],
    ...(editorThemeEntry ? [editorThemeEntry] : []),
    ...getTitlebarEntries(),
    ...getSystemTrayEntries({ showSystemTray: supportsSystemTray }),
    ...getMenuBarIconEntries({ showMenuBarIcon: isDesktopMac }),
    ...appIconEntries
  ]
  const advancedMatches = matchesSettingsSearch(searchQuery, advancedEntries)
  const showAdvanced = !isSearching || advancedMatches
  const themeSlotDescription = t(
    'auto.components.settings.AppearanceInterfaceSection.themeSlot.description',
    'App colors for this mode.'
  )
  const renderThemePair = (
    themeSlot: (typeof themeSlots)[number],
    editorSlot: (typeof editorThemeSlots)[number],
    primary: boolean
  ): React.JSX.Element => (
    <>
      <SearchableSetting
        title={themeSlot.title}
        description={themeSlotDescription}
        keywords={themeSlotEntries[themeSlot.base].keywords}
        forceVisible={primary ? forceVisiblePrimary : undefined}
      >
        <SettingsRow
          label={themeSlot.title}
          control={
            <AppearanceThemeSlotSelect
              base={themeSlot.base}
              label={themeSlot.title}
              settings={settings}
              updateSettings={updateSettings}
            />
          }
        />
      </SearchableSetting>
      <SearchableSetting
        id={primary ? APPEARANCE_EDITOR_THEME_SETTING_ID : undefined}
        title={editorSlot.title}
        description={editorThemeEntry?.description}
        keywords={editorThemeEntry?.keywords ?? []}
        forceVisible={primary ? forceVisiblePrimary : undefined}
      >
        <SettingsRow
          label={editorSlot.title}
          description={editorSlot.description}
          control={
            <CodeEditorThemeSelect
              base={editorSlot.base}
              label={editorSlot.title}
              settings={settings}
              updateSettings={updateSettings}
            />
          }
        />
      </SearchableSetting>
    </>
  )

  return (
    <>
      <SearchableSetting
        title={themeLabel}
        description={themeEntry?.description}
        keywords={themeEntry?.keywords}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={themeLabel}
          control={
            <AppearanceThemeControl
              label={themeLabel}
              settings={settings}
              updateSettings={updateSettings}
              applyTheme={applyTheme}
            />
          }
        />
      </SearchableSetting>

      {renderThemePair(activeThemeSlot, activeEditorSlot, true)}

      {pluginIconThemes.length > 0 ? (
        <SearchableSetting
          title={iconThemeTitle}
          description={t(
            'auto.components.settings.AppearanceInterfaceSection.pluginIconTheme.description',
            'File and folder icons from an enabled plugin.'
          )}
          keywords={pluginIconThemeEntry.keywords}
          forceVisible={forceVisiblePrimary}
        >
          <SettingsRow
            label={iconThemeTitle}
            control={
              <SettingsSearchableSelect
                ariaLabel={iconThemeTitle}
                value={
                  pluginIconThemes.find((theme) => theme.id === settings.pluginIconTheme)?.id ??
                  'built-in'
                }
                onValueChange={(value) =>
                  updateSettings({
                    pluginIconTheme:
                      pluginIconThemes.find((theme) => theme.id === value)?.id ?? null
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
                      { value: 'built-in', label: iconThemes.builtIn },
                      ...pluginIconThemes.map((theme) => ({
                        value: theme.id,
                        label: iconThemes.labels.get(theme.id) ?? theme.label
                      }))
                    ]
                  }
                ]}
              />
            }
          />
        </SearchableSetting>
      ) : null}

      {SHOW_UI_LANGUAGE_SETTING ? (
        <AppearanceLanguageSetting
          uiLanguage={settings.uiLanguage}
          forceVisible={forceVisiblePrimary}
        />
      ) : null}

      {/* getZoomEntries is empty in paired browsers, where UI zoom is desktop-only. */}
      {zoomEntry ? (
        <SearchableSetting
          title={t('auto.components.settings.AppearancePane.173edfb768', 'UI zoom')}
          description={zoomEntry.description}
          keywords={zoomEntry.keywords}
          forceVisible={forceVisiblePrimary}
        >
          <SettingsRow
            label={t('auto.components.settings.AppearancePane.173edfb768', 'UI zoom')}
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

      <SearchableSetting
        title={t('auto.components.settings.AppearancePane.657a7230a2', 'IDE font')}
        description={typographyEntry?.description}
        keywords={typographyEntry?.keywords}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={t('auto.components.settings.AppearancePane.657a7230a2', 'IDE font')}
          control={
            <AppFontFamilyControl
              value={settings.appFontFamily}
              suggestions={fontSuggestions}
              updateSettings={updateSettings}
              onRequestSuggestions={onRequestFontSuggestions}
            />
          }
        />
      </SearchableSetting>

      {showAdvanced ? (
        <SettingsGroupDisclosure
          description={t(
            'settings.appearance.moreInterfaceDescription',
            'Inactive mode theme, titlebar, menu bar, and app icon'
          )}
          forceOpen={isSearching && advancedMatches}
        >
          {renderThemePair(inactiveThemeSlot, inactiveEditorSlot, false)}

          <SearchableSetting
            title={t('auto.components.settings.AppearancePane.8063dd3b6b', 'Titlebar app name')}
            description={titlebarEntry?.description}
            keywords={titlebarEntry?.keywords}
          >
            <SettingsSwitchRow
              label={t('auto.components.settings.AppearancePane.8063dd3b6b', 'Titlebar app name')}
              checked={settings.showTitlebarAppName}
              onChange={() =>
                updateSettings({ showTitlebarAppName: !settings.showTitlebarAppName })
              }
            />
          </SearchableSetting>

          {supportsSystemTray ? (
            <SearchableSetting
              title={t(
                'auto.components.settings.AppearancePane.95a5581f66',
                'Minimize to tray on close'
              )}
              description={systemTrayEntry?.description}
              keywords={systemTrayEntry?.keywords}
            >
              <SettingsSwitchRow
                label={t(
                  'auto.components.settings.AppearancePane.95a5581f66',
                  'Minimize to tray on close'
                )}
                // Explain the non-obvious platform restriction and keep-running consequence.
                description={t(
                  'auto.components.settings.AppearancePane.b707773a0d',
                  'When enabled, closing the window keeps Orca running in the system tray instead of quitting. On Linux, if a system tray host cannot be confirmed, the window is minimized instead.'
                )}
                checked={settings.minimizeToTrayOnClose === true}
                onChange={() =>
                  updateSettings({ minimizeToTrayOnClose: !settings.minimizeToTrayOnClose })
                }
              />
            </SearchableSetting>
          ) : null}

          {isDesktopMac ? (
            <SearchableSetting
              title={t('settings.appearance.menuBarIcon.026624e2ec', 'Show menu bar icon')}
              description={menuBarIconEntry?.description}
              keywords={menuBarIconEntry?.keywords}
            >
              <SettingsSwitchRow
                label={t('settings.appearance.menuBarIcon.026624e2ec', 'Show menu bar icon')}
                // Hiding the status item preserves Dock activation and close-keeps-running behavior.
                description={t(
                  'settings.appearance.menuBarIcon.description',
                  'Keep an Orca shortcut and activity indicator in the macOS menu bar.'
                )}
                checked={settings.showMenuBarIcon !== false}
                onChange={() =>
                  updateSettings({ showMenuBarIcon: settings.showMenuBarIcon === false })
                }
              />
            </SearchableSetting>
          ) : null}

          <SearchableSetting
            title={t('auto.components.settings.AppearancePane.907888cd09', 'App icon')}
            description={t(
              'auto.components.settings.AppearancePane.0cd9b8228f',
              'Choose the app icon shown in the Dock and window switcher.'
            )}
            keywords={appIconEntries.flatMap((entry) => [
              entry.title,
              entry.description ?? '',
              ...(entry.keywords ?? [])
            ])}
            className="py-3"
          >
            <AppIconSelector
              value={normalizeAppIconId(settings.appIcon)}
              onChange={(appIcon) => updateSettings({ appIcon })}
            />
          </SearchableSetting>
        </SettingsGroupDisclosure>
      ) : null}
    </>
  )
}
