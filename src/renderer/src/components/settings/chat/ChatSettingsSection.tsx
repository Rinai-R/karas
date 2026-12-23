import { SlidersHorizontal } from 'lucide-react'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import type { SourceControlAiSettingsPatch } from '../../../../../shared/source-control/ai/settings/source-control-ai-settings-types'
import { AgentDefaultSurfaceSection } from '../agents/surfaces/AgentDefaultSurfaceSection'
import type { SettingsHostScope } from '../host-scope/settings-host-scope'
import { matchesSettingsSearch, type SettingsSearchEntry } from '../search/settings-search'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { SettingsSection } from '../section-layout/SettingsSection'
import { ChatAdvancedSettings } from './ChatAdvancedSettings'
import { ChatAgentCapabilities } from './ChatAgentCapabilities'
import { ChatAgentLaunchSettings } from './ChatAgentLaunchSettings'
import { ChatBehaviorSetting } from './ChatBehaviorSetting'
import { SettingsIconRow } from '../form-controls/SettingsIconRow'
import { getChatLaunchEntriesByKey, getChatLaunchTitle } from './chat-launch-search'
import { ChatLayoutSettings } from './ChatLayoutSettings'
import { ChatVisualSettings } from './ChatVisualSettings'

export function ChatSettingsSection({
  settings,
  updateSettings,
  writeSourceControlAiSettings,
  onChatPromptDirtyChange,
  chatPromptDiscardSignal,
  hasUnsavedChatPromptChanges = false,
  searchEntries,
  showDesktopOnlySettings,
  hostScope,
  isMounted
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void | Promise<void>
  writeSourceControlAiSettings: (patch: SourceControlAiSettingsPatch) => Promise<void>
  onChatPromptDirtyChange?: (dirty: boolean) => void
  chatPromptDiscardSignal?: number
  hasUnsavedChatPromptChanges?: boolean
  searchEntries: SettingsSearchEntry[]
  showDesktopOnlySettings: boolean
  hostScope: SettingsHostScope
  isMounted: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const query = useAppStoreKey('settingsSearchQuery')
  const title = t('settings.navigation.chatPage', 'Chat & Agents')
  const showAll = matchesSettingsSearch(query, [{ title }])
  const launchTitle = getChatLaunchTitle(t)
  const launchEntries = getChatLaunchEntriesByKey(t)
  const showLaunch = showAll || matchesSettingsSearch(query, [{ title: launchTitle }])
  return (
    <SettingsSection
      id="chat"
      title={title}
      searchEntries={searchEntries}
      forceVisible={hasUnsavedChatPromptChanges}
    >
      {isMounted ? (
        <>
          {showDesktopOnlySettings ? (
            <ChatVisualSettings
              settings={settings}
              updateSettings={updateSettings}
              forceVisible={showAll}
            />
          ) : null}
          {showDesktopOnlySettings &&
          (showLaunch || matchesSettingsSearch(query, Object.values(launchEntries))) ? (
            <div id="chat-agents" className="scroll-mt-8">
              <SettingsGroup id="chat-launch" title={launchTitle}>
                <SearchableSetting
                  {...launchEntries.default}
                  id={launchEntries.default.targetSectionId}
                  className="max-w-none"
                  forceVisible={showLaunch}
                >
                  <SettingsIconRow icon={<SlidersHorizontal className="size-5" />}>
                    <AgentDefaultSurfaceSection settings={settings} presentation="switch" />
                  </SettingsIconRow>
                </SearchableSetting>
                <ChatAgentLaunchSettings
                  settings={settings}
                  updateSettings={updateSettings}
                  forceVisible={showLaunch}
                />
              </SettingsGroup>
            </div>
          ) : null}
          <ChatAgentCapabilities showComputerUse={showDesktopOnlySettings} forceVisible={showAll} />
          <ChatLayoutSettings
            settings={settings}
            updateSettings={updateSettings}
            forceVisible={showAll}
          />
          <ChatBehaviorSetting
            settings={settings}
            updateSettings={updateSettings}
            forceVisible={showAll}
          />
          <ChatAdvancedSettings
            settings={settings}
            updateSettings={updateSettings}
            writeSourceControlAiSettings={writeSourceControlAiSettings}
            onChatPromptDirtyChange={onChatPromptDirtyChange}
            chatPromptDiscardSignal={chatPromptDiscardSignal}
            hasUnsavedChatPromptChanges={hasUnsavedChatPromptChanges}
            showDesktopOnlySettings={showDesktopOnlySettings}
            hostScope={hostScope}
            forceVisible={showAll}
          />
        </>
      ) : null}
    </SettingsSection>
  )
}
