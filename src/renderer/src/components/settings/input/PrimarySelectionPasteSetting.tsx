import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { isDefaultPrimarySelectionMiddleClickPasteUserAgent } from '@/hooks/clipboard/primary-selection/usePrimarySelectionPaste'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { getPrimarySelectionPasteSearchEntries } from './input-search'

export function PrimarySelectionPasteSetting({
  settings,
  updateSettings
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
}): React.JSX.Element {
  const [entry] = getPrimarySelectionPasteSearchEntries()
  const enabled =
    settings.primarySelectionMiddleClickPaste ??
    isDefaultPrimarySelectionMiddleClickPasteUserAgent()
  return (
    <SearchableSetting {...entry} id={entry.targetSectionId}>
      <SettingsSwitchRow
        label={entry.title}
        description={entry.description}
        checked={enabled}
        onChange={() => updateSettings({ primarySelectionMiddleClickPaste: !enabled })}
      />
    </SearchableSetting>
  )
}
