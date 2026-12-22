import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { useTranslate } from '@/i18n/use-translate'
import { getReduceVisualEffectsEntry } from './appearance-reduce-visual-effects-search'

export function ReduceVisualEffectsSetting({
  enabled,
  updateSettings,
  forceVisible = false
}: {
  enabled: boolean
  updateSettings: (updates: Partial<GlobalSettings>) => void
  forceVisible?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const entry = getReduceVisualEffectsEntry(t)
  return (
    <SearchableSetting {...entry} forceVisible={forceVisible}>
      <SettingsSwitchRow
        label={entry.title}
        description={entry.description}
        checked={enabled}
        onChange={() => updateSettings({ reduceVisualEffects: !enabled })}
      />
    </SearchableSetting>
  )
}
