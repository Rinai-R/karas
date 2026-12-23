import type React from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { SHOW_UI_LANGUAGE_SETTING } from '@/i18n/supported-languages'
import { useTranslate } from '@/i18n/use-translate'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { AppIconSetting } from './AppIconSelector'
import { AppearanceLanguageSetting } from './AppearanceLanguageSetting'
import { getThemeEntries } from './appearance-theme-slot-search'
import { AppearanceThemeControl } from './themes/AppearanceThemeControl'
import type { AppIconChoice } from './use-app-icon-choice'

export function AppearanceInterfaceSection({
  settings,
  updateSettings,
  applyTheme,
  appIcon,
  forceVisiblePrimary = false
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  applyTheme: (theme: 'system' | 'dark' | 'light') => void
  appIcon: AppIconChoice
  forceVisiblePrimary?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const themeEntry = getThemeEntries()[0]
  const themeLabel = t('auto.components.settings.AppearancePane.932ff1fbff', 'Theme')
  return (
    <>
      {SHOW_UI_LANGUAGE_SETTING ? (
        <AppearanceLanguageSetting
          uiLanguage={settings.uiLanguage}
          forceVisible={forceVisiblePrimary}
        />
      ) : null}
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
      <AppIconSetting choice={appIcon} forceVisible={forceVisiblePrimary} />
    </>
  )
}
