import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  nativeChatShowsCiResultLines,
  nativeChatShowsTurnDiffSummary
} from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { SettingsGroupSubsection } from '../section-layout/SettingsGroup'
import { matchesSettingsSearch } from '../search/settings-search'
import {
  getChatTurnActivityEntriesByKey,
  getChatTurnActivityTitle
} from './chat-turn-activity-search'
import { useTranslate } from '../../../i18n/use-translate'

/** What a turn did, shown under its reply: each switch also has a Hide on its card. */
export function ChatTurnActivitySetting({
  settings,
  updateSettings,
  forceVisible: forcePage
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  forceVisible: boolean
}): React.JSX.Element | null {
  const t = useTranslate()
  const query = useAppStoreKey('settingsSearchQuery')
  const entries = getChatTurnActivityEntriesByKey()
  const title = getChatTurnActivityTitle(t)
  const forceVisible = forcePage || matchesSettingsSearch(query, [{ title }])
  if (!forceVisible && !matchesSettingsSearch(query, Object.values(entries))) {
    return null
  }
  const turnDiffsShown = nativeChatShowsTurnDiffSummary(settings)
  const openedPullRequestsShown = settings.nativeChatOpenedPullRequests !== false
  const ciResultLinesShown = nativeChatShowsCiResultLines(settings)
  return (
    <SettingsGroupSubsection id="chat-turn-activity" title={title}>
      <SearchableSetting
        {...entries.turnDiffs}
        id={entries.turnDiffs.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.turnDiffs.title}
          description={entries.turnDiffs.description}
          checked={turnDiffsShown}
          ariaLabel={entries.turnDiffs.title}
          onChange={() => updateSettings({ nativeChatTurnDiffSummary: !turnDiffsShown })}
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.openedPullRequests}
        id={entries.openedPullRequests.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.openedPullRequests.title}
          description={entries.openedPullRequests.description}
          checked={openedPullRequestsShown}
          ariaLabel={entries.openedPullRequests.title}
          onChange={() =>
            updateSettings({ nativeChatOpenedPullRequests: !openedPullRequestsShown })
          }
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.ciResultLines}
        id={entries.ciResultLines.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.ciResultLines.title}
          description={entries.ciResultLines.description}
          checked={ciResultLinesShown}
          ariaLabel={entries.ciResultLines.title}
          onChange={() => updateSettings({ nativeChatCiResultLines: !ciResultLinesShown })}
        />
      </SearchableSetting>
    </SettingsGroupSubsection>
  )
}
