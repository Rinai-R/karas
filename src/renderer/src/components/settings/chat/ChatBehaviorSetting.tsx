import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { useTranslate } from '@/i18n/use-translate'
import type { RuntimeClientTarget } from '../../../../../shared/remote-runtime/host-catalog/runtime-client-target'
import {
  useChatSettingsOwnPermissions,
  useStructuredAgentSessionHostQueuesMessages
} from '@/runtime/native-chat/host-capabilities/structured-agent-session-host-capability'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { ChatPermissionSetting } from './ChatPermissionSetting'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { nativeChatQueueFollowUps } from '../../../../../shared/native-chat/input/composer/native-chat-follow-up-behavior'
import { nativeChatScrollsToLatestOnSend } from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { getChatBehaviorEntriesByKey, getChatBehaviorTitle } from './chat-behavior-search'
import { getChatPermissionSearchEntry } from './chat-permission-search'
import { matchesSettingsSearch } from '../search/settings-search'

// Edit this machine’s runtime; older paired hosts ignore queueing and send follow-ups immediately.
const STRUCTURED_CHAT_HOST: RuntimeClientTarget = { kind: 'local' }

export function ChatBehaviorSetting({
  settings,
  updateSettings,
  forceVisible: forcePage
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  forceVisible: boolean
}): React.JSX.Element | null {
  const t = useTranslate()
  const typedPermissions = useChatSettingsOwnPermissions()
  const query = useAppStoreKey('settingsSearchQuery')
  // A host without the capability ignores the preference; the choice would do nothing.
  const hostQueuesMessages = useStructuredAgentSessionHostQueuesMessages(STRUCTURED_CHAT_HOST)
  const { scrollToLatestOnSend, queueFollowUps } = getChatBehaviorEntriesByKey()
  const title = getChatBehaviorTitle(t)
  const forceVisible = forcePage || matchesSettingsSearch(query, [{ title }])
  const rows = [
    ...(settings.nativeChatPermissionMode !== undefined
      ? [getChatPermissionSearchEntry(typedPermissions)]
      : []),
    scrollToLatestOnSend,
    ...(hostQueuesMessages ? [queueFollowUps] : [])
  ]
  if (!forceVisible && !matchesSettingsSearch(query, rows)) {
    return null
  }
  const scrollsOnSend = nativeChatScrollsToLatestOnSend(settings)
  const queues = nativeChatQueueFollowUps(settings)
  return (
    <SettingsGroup id="chat-behavior" title={title}>
      <ChatPermissionSetting
        settings={settings}
        updateSettings={updateSettings}
        forceVisible={forceVisible}
      />
      <SearchableSetting
        {...scrollToLatestOnSend}
        id={scrollToLatestOnSend.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={scrollToLatestOnSend.title}
          checked={scrollsOnSend}
          onChange={() => updateSettings({ nativeChatScrollToLatestOnSend: !scrollsOnSend })}
        />
      </SearchableSetting>
      {hostQueuesMessages ? (
        <SearchableSetting
          {...queueFollowUps}
          id={queueFollowUps.targetSectionId}
          forceVisible={forceVisible}
          className="max-w-none"
        >
          <SettingsSwitchRow
            label={queueFollowUps.title}
            checked={queues}
            onChange={() => updateSettings({ nativeChatQueueFollowUps: !queues })}
          />
        </SearchableSetting>
      ) : null}
    </SettingsGroup>
  )
}
