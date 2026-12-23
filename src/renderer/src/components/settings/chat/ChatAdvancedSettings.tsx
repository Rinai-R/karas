import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import type { SourceControlAiSettingsPatch } from '../../../../../shared/source-control/ai/settings/source-control-ai-settings-types'
import { AGENT_SESSION_USAGE_LIMIT_AUTO_CONTINUE_RUNTIME_CAPABILITY } from '../../../../../shared/agent-session/lifecycle/operations/agent-session-create-capabilities'
import { useTranslate } from '@/i18n/use-translate'
import { useStructuredAgentSessionHostCapabilityState } from '@/runtime/native-chat/host-capabilities/structured-agent-session-host-capability'
import { appStoreActions } from '@/store/actions'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { AGENTS_INSTALLED_SECTION_ID } from '../agents/agents-search'
import { AppearanceChatSection } from '../appearance/chat/AppearanceChatSection'
import {
  getChatTypographySearchEntries,
  getChatTypographyTitle
} from '../appearance/chat/chat-appearance-search'
import { SettingsNavigationRow } from '../form-controls/SettingsNavigationRow'
import type { SettingsHostScope } from '../host-scope/settings-host-scope'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../search/settings-search'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroup, SettingsGroupSubsection } from '../section-layout/SettingsGroup'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { ChatAdvancedBehaviorRows } from './ChatAdvancedBehaviorRows'
import { getChatAgentSettingsEntriesByKey } from './chat-agent-settings-search'
import { getChatBehaviorEntriesByKey } from './chat-behavior-search'
import { getChatNamingSearchEntry } from './chat-naming-search'
import { ChatNamingSetting } from './ChatNamingSetting'
import { ChatAgentPermissionList } from './ChatPermissionSetting'
import { getChatTurnActivitySearchEntries } from './chat-turn-activity-search'
import { ChatTurnActivitySetting } from './ChatTurnActivitySetting'

/** Every chat setting the page doesn't show up front, behind one disclosure. */
export function ChatAdvancedSettings({
  settings,
  updateSettings,
  writeSourceControlAiSettings,
  onChatPromptDirtyChange,
  chatPromptDiscardSignal,
  hasUnsavedChatPromptChanges,
  showDesktopOnlySettings,
  hostScope,
  forceVisible
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void | Promise<void>
  writeSourceControlAiSettings: (patch: SourceControlAiSettingsPatch) => Promise<void>
  onChatPromptDirtyChange?: (dirty: boolean) => void
  chatPromptDiscardSignal?: number
  hasUnsavedChatPromptChanges: boolean
  showDesktopOnlySettings: boolean
  hostScope: SettingsHostScope
  forceVisible: boolean
}): React.JSX.Element | null {
  const t = useTranslate()
  const query = useAppStoreKey('settingsSearchQuery')
  const hostContinuesUsageLimits =
    useStructuredAgentSessionHostCapabilityState(
      hostScope.target,
      AGENT_SESSION_USAGE_LIMIT_AUTO_CONTINUE_RUNTIME_CAPABILITY
    ) === 'supported'
  const entries = getChatBehaviorEntriesByKey()
  const agentEntries = getChatAgentSettingsEntriesByKey()
  const { agentSettings } = agentEntries
  const typographyTitle = getChatTypographyTitle(t)
  const typographyEntries = getChatTypographySearchEntries(t)
  const rowMatches =
    normalizeSettingsSearchQuery(query) !== '' &&
    matchesSettingsSearch(query, [
      ...Object.values(agentEntries),
      ...Object.values(entries).filter(
        (entry) =>
          entry !== entries.scrollToLatestOnSend &&
          entry !== entries.queueFollowUps &&
          (hostContinuesUsageLimits || entry !== entries.autoContinueAfterUsageLimit)
      ),
      ...getChatTurnActivitySearchEntries(t),
      ...(showDesktopOnlySettings ? [getChatNamingSearchEntry()] : []),
      ...typographyEntries
    ])
  if (!forceVisible && !hasUnsavedChatPromptChanges && !rowMatches) {
    return null
  }
  return (
    <SettingsGroup>
      <SettingsGroupDisclosure flush forceOpen={rowMatches || hasUnsavedChatPromptChanges}>
        <SearchableSetting
          {...agentSettings}
          id={agentSettings.targetSectionId}
          forceVisible={forceVisible}
          className="max-w-none"
        >
          <SettingsNavigationRow
            title={agentSettings.title}
            description={agentSettings.description}
            onClick={() =>
              appStoreActions.openSettingsTarget({
                pane: 'agents',
                repoId: null,
                sectionId: AGENTS_INSTALLED_SECTION_ID
              })
            }
          />
        </SearchableSetting>
        <ChatAgentPermissionList settings={settings} forceVisible={forceVisible} />
        <ChatAdvancedBehaviorRows
          settings={settings}
          updateSettings={updateSettings}
          hostScope={hostScope}
          hostContinuesUsageLimits={hostContinuesUsageLimits}
          forceVisible={forceVisible}
        />
        <ChatTurnActivitySetting
          settings={settings}
          updateSettings={updateSettings}
          forceVisible={forceVisible}
        />
        {showDesktopOnlySettings ? (
          <ChatNamingSetting
            key={chatPromptDiscardSignal}
            settings={settings}
            updateSettings={updateSettings}
            writeSourceControlAiSettings={writeSourceControlAiSettings}
            hostScope={hostScope}
            onDirtyChange={onChatPromptDirtyChange}
            forceVisible={forceVisible || hasUnsavedChatPromptChanges}
          />
        ) : null}
        {forceVisible || matchesSettingsSearch(query, typographyEntries) ? (
          <SettingsGroupSubsection id="chat-typography" title={typographyTitle}>
            <AppearanceChatSection
              settings={settings}
              updateSettings={updateSettings}
              forceVisiblePrimary={
                forceVisible || matchesSettingsSearch(query, [{ title: typographyTitle }])
              }
            />
          </SettingsGroupSubsection>
        ) : null}
      </SettingsGroupDisclosure>
    </SettingsGroup>
  )
}
