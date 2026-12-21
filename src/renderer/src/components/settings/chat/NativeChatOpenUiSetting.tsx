import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { matchesSettingsSearch } from '../search/settings-search'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { getChatOpenUiSearchEntry } from './chat-openui-search'

export function NativeChatOpenUiSetting({
  settings,
  updateSettings,
  forceVisible = false
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  forceVisible?: boolean
}): React.JSX.Element | null {
  const t = useTranslate()
  const query = useAppStoreKey('settingsSearchQuery')
  const entry = getChatOpenUiSearchEntry(t)
  if (!forceVisible && !matchesSettingsSearch(query, [entry])) {
    return null
  }
  const enabled = settings.nativeChatOpenUi === true
  return (
    <SettingsGroup>
      <SearchableSetting
        {...entry}
        id="chat-openui"
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entry.title}
          description={entry.description}
          checked={enabled}
          ariaLabel={t('components.settings.nativeChat.openUiToggleLabel', 'Toggle OpenUI cards')}
          onChange={() => updateSettings({ nativeChatOpenUi: !enabled })}
        />
      </SearchableSetting>
    </SettingsGroup>
  )
}
