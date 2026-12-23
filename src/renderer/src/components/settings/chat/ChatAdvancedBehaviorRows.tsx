import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { useTranslate } from '@/i18n/use-translate'
import {
  nativeChatMarksNewMessages,
  nativeChatShowsPromptSuggestions
} from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import type { SettingsHostScope } from '../host-scope/settings-host-scope'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { getChatBehaviorEntriesByKey } from './chat-behavior-search'
import { NativeChatHostSwitchSetting } from './NativeChatHostSwitchSetting'
import { NativeChatIdleStopSetting } from './NativeChatIdleStopSetting'
import { NativeChatShellEnvironmentSetting } from './NativeChatShellEnvironmentSetting'

export function ChatAdvancedBehaviorRows({
  settings,
  updateSettings,
  hostScope,
  hostContinuesUsageLimits,
  forceVisible
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  /** The host picked in Settings; host-run switches read and write it. */
  hostScope: SettingsHostScope
  hostContinuesUsageLimits: boolean
  forceVisible: boolean
}): React.JSX.Element {
  const t = useTranslate()
  // Only force-on locally; older remote hosts may still treat switching and auto-continue separately.
  const automaticSwitchingOn =
    hostScope.target.kind === 'local' && settings.automaticAccountSwitching === true
  const entries = getChatBehaviorEntriesByKey()
  const resumeOnRestartEnabled = settings.nativeChatResumeWorkOnRestart === true
  const markNewMessages = nativeChatMarksNewMessages(settings)
  const linkPreviewsEnabled = settings.nativeChatLinkPreviews !== false
  const composerSpellcheckEnabled = settings.nativeChatComposerSpellcheck !== false
  const composerMarkdownEnabled = settings.nativeChatComposerMarkdown !== false
  const composerDetailsShown = settings.nativeChatComposerDetails === true
  const continueInTerminalButtonShown = settings.nativeChatContinueInTerminalButton !== false
  const promptSuggestions = nativeChatShowsPromptSuggestions(settings)
  return (
    <>
      <SearchableSetting
        {...entries.resumeOnRestart}
        id={entries.resumeOnRestart.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.resumeOnRestart.title}
          description={entries.resumeOnRestart.description}
          checked={resumeOnRestartEnabled}
          ariaLabel={t(
            'auto.components.settings.ExperimentalPane.nativeChat.resumeToggleLabel',
            'Toggle automatic resume after a restart'
          )}
          onChange={() =>
            updateSettings({ nativeChatResumeWorkOnRestart: !resumeOnRestartEnabled })
          }
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.idleStop}
        id={entries.idleStop.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <NativeChatIdleStopSetting
          settings={settings}
          updateSettings={updateSettings}
          hostScope={hostScope}
          title={entries.idleStop.title}
          description={entries.idleStop.description}
        />
      </SearchableSetting>
      {hostContinuesUsageLimits ? (
        <SearchableSetting
          {...entries.autoContinueAfterUsageLimit}
          id={entries.autoContinueAfterUsageLimit.targetSectionId}
          forceVisible={forceVisible}
          className="max-w-none"
        >
          {automaticSwitchingOn ? (
            <SettingsSwitchRow
              label={entries.autoContinueAfterUsageLimit.title}
              description={t(
                'components.settings.nativeChat.usageLimitContinueForcedBySwitching',
                'Always on while Switch accounts automatically is on.'
              )}
              checked
              disabled
              ariaLabel={entries.autoContinueAfterUsageLimit.title}
              onChange={() => {}}
            />
          ) : (
            <NativeChatHostSwitchSetting
              settings={settings}
              hostScope={hostScope}
              settingKey="nativeChatAutoContinueAfterUsageLimit"
              label={entries.autoContinueAfterUsageLimit.title}
              description={entries.autoContinueAfterUsageLimit.description}
              ariaLabel={t(
                'components.settings.nativeChat.usageLimitContinueToggleLabel',
                'Toggle continuing chats when a usage limit resets'
              )}
            />
          )}
        </SearchableSetting>
      ) : null}
      <SearchableSetting
        {...entries.idleCompaction}
        id={entries.idleCompaction.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <NativeChatHostSwitchSetting
          settings={settings}
          hostScope={hostScope}
          settingKey="nativeChatIdleCompaction"
          label={entries.idleCompaction.title}
          description={entries.idleCompaction.description}
          ariaLabel={t(
            'components.settings.nativeChat.idleCompactionToggleLabel',
            'Toggle compacting idle Claude chats'
          )}
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.claudeArtifactTool}
        id={entries.claudeArtifactTool.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <NativeChatHostSwitchSetting
          settings={settings}
          hostScope={hostScope}
          settingKey="nativeChatClaudeArtifactTool"
          label={entries.claudeArtifactTool.title}
          description={entries.claudeArtifactTool.description}
          ariaLabel={entries.claudeArtifactTool.title}
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.markNewMessages}
        id={entries.markNewMessages.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.markNewMessages.title}
          description={entries.markNewMessages.description}
          checked={markNewMessages}
          ariaLabel={entries.markNewMessages.title}
          onChange={() => updateSettings({ nativeChatMarkNewMessages: !markNewMessages })}
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.linkPreviews}
        id={entries.linkPreviews.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.linkPreviews.title}
          description={entries.linkPreviews.description}
          checked={linkPreviewsEnabled}
          ariaLabel={t(
            'components.settings.nativeChat.linkPreviewsToggleLabel',
            'Toggle link previews'
          )}
          onChange={() => updateSettings({ nativeChatLinkPreviews: !linkPreviewsEnabled })}
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.composerSpellcheck}
        id={entries.composerSpellcheck.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.composerSpellcheck.title}
          description={entries.composerSpellcheck.description}
          checked={composerSpellcheckEnabled}
          ariaLabel={entries.composerSpellcheck.title}
          onChange={() =>
            updateSettings({ nativeChatComposerSpellcheck: !composerSpellcheckEnabled })
          }
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.composerMarkdown}
        id={entries.composerMarkdown.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.composerMarkdown.title}
          description={entries.composerMarkdown.description}
          checked={composerMarkdownEnabled}
          ariaLabel={entries.composerMarkdown.title}
          onChange={() => updateSettings({ nativeChatComposerMarkdown: !composerMarkdownEnabled })}
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.composerDetails}
        id={entries.composerDetails.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.composerDetails.title}
          checked={composerDetailsShown}
          onChange={() => updateSettings({ nativeChatComposerDetails: !composerDetailsShown })}
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.continueInTerminalButton}
        id={entries.continueInTerminalButton.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.continueInTerminalButton.title}
          checked={continueInTerminalButtonShown}
          onChange={() =>
            updateSettings({ nativeChatContinueInTerminalButton: !continueInTerminalButtonShown })
          }
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.promptSuggestions}
        id={entries.promptSuggestions.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <SettingsSwitchRow
          label={entries.promptSuggestions.title}
          description={entries.promptSuggestions.description}
          checked={promptSuggestions}
          ariaLabel={entries.promptSuggestions.title}
          onChange={() => updateSettings({ nativeChatPromptSuggestions: !promptSuggestions })}
        />
      </SearchableSetting>
      <SearchableSetting
        {...entries.shellEnvironment}
        id={entries.shellEnvironment.targetSectionId}
        forceVisible={forceVisible}
        className="max-w-none"
      >
        <NativeChatShellEnvironmentSetting
          settings={settings}
          updateSettings={updateSettings}
          hostScope={hostScope}
        />
      </SearchableSetting>
    </>
  )
}
