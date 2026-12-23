import { CodeXml, PanelsTopLeft } from 'lucide-react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { matchesSettingsSearch } from '../search/settings-search'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { getChatInlineVisualsSearchEntry } from './chat-inline-visuals-search'
import { getChatOpenUiSearchEntry, getChatVisualsTitle } from './chat-openui-search'
import { SettingsIconRow } from '../form-controls/SettingsIconRow'

export function ChatVisualSettings({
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
  const inlineVisuals = getChatInlineVisualsSearchEntry()
  const openUi = getChatOpenUiSearchEntry(t)
  if (!forceVisible && !matchesSettingsSearch(query, [inlineVisuals, openUi])) {
    return null
  }
  const inlineVisualsOn = settings.nativeChatInlineVisuals !== false
  const openUiOn = settings.nativeChatOpenUi === true
  return (
    <SettingsGroup id="chat-visuals" title={getChatVisualsTitle(t)}>
      <SearchableSetting
        {...inlineVisuals}
        id={inlineVisuals.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none border-t-0!"
      >
        <SettingsIconRow icon={<CodeXml className="size-5" />}>
          <SettingsSwitchRow
            className="border-t border-border"
            label={inlineVisuals.title}
            description={inlineVisuals.description}
            checked={inlineVisualsOn}
            onChange={() => updateSettings({ nativeChatInlineVisuals: !inlineVisualsOn })}
          />
        </SettingsIconRow>
      </SearchableSetting>
      <SearchableSetting
        {...openUi}
        id={openUi.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none border-t-0!"
      >
        <SettingsIconRow icon={<PanelsTopLeft className="size-5" />}>
          <SettingsSwitchRow
            className="border-t border-border"
            label={openUi.title}
            description={openUi.description}
            checked={openUiOn}
            onChange={() => updateSettings({ nativeChatOpenUi: !openUiOn })}
          />
        </SettingsIconRow>
      </SearchableSetting>
    </SettingsGroup>
  )
}
