import { useId } from 'react'
import { ChevronRight } from 'lucide-react'
import { useChatPermissionSettings } from './use-chat-permission-settings'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  AGENT_CHAT_PERMISSION_MODES,
  newChatPermissionModeForSettings
} from '../../../../../shared/agent-launch/permissions/agent-chat-permission-mode'
import { agentChatPermissionModes } from '../../../../../shared/agent-launch/permissions/agent-chat-permission-support'
import { TUI_AGENT_DISPLAY_NAMES } from '../../../../../shared/agent-launch/catalog/tui-agent-display-names'
import {
  AGENT_PERMISSION_CHOICES,
  isAgentPermissionChoice,
  PERMISSION_CHOICE_AGENTS,
  type AgentPermissionChoice
} from '../../../../../shared/agent-launch/permissions/tui-agent-permission-choice'
import { agentPermissionChoiceLabel } from '../../agent/launch-settings/agent-permission-choice-label'
import { Button } from '../../ui/button'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../ui/select'
import { NativeChatPermissionModePicker } from '../../native-chat/session/options/controls/NativeChatPermissionModePicker'
import { nativeChatPermissionModeLabel } from '../../native-chat/session/options/controls/native-chat-permission-mode-labels'
import { AGENT_PERMISSIONS_SECTION_ID } from '../agents/agents-search'
import { useLocalAgentLaunchMutations } from '../agents/launch/use-local-agent-launch-mutations'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { SettingsGroupNestedRows } from '../section-layout/SettingsGroup'
import { getChatAgentSettingsEntriesByKey } from './chat-agent-settings-search'
import { getChatPermissionSearchEntry } from './chat-permission-search'
import { useTranslate } from '@/i18n/use-translate'
import { appStoreActions } from '@/store/actions'

type ChatPermissionSettingProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  forceVisible: boolean
}

/** What every new chat may do unless its agent has its own permission. */
export function ChatPermissionSetting({
  settings,
  updateSettings,
  forceVisible
}: ChatPermissionSettingProps): React.JSX.Element | null {
  const t = useTranslate()
  const labelId = useId()
  const { capability, web } = useChatPermissionSettings(settings)
  if (settings.nativeChatPermissionMode === undefined) {
    return null
  }
  const supported = capability === 'supported'
  const entry = getChatPermissionSearchEntry(capability !== 'unsupported')
  const control =
    capability === 'unsupported' ? (
      <NativeChatPermissionModePicker
        current={settings.nativeChatPermissionMode}
        modes={AGENT_CHAT_PERMISSION_MODES}
        onSelect={(mode) => updateSettings({ nativeChatPermissionMode: mode })}
      />
    ) : web || settings.agentPermissionDefault === undefined ? (
      <Button
        variant="ghost"
        size="xs"
        disabled={!supported}
        onClick={() =>
          appStoreActions.openSettingsTarget({
            pane: 'agents',
            repoId: null,
            sectionId: AGENT_PERMISSIONS_SECTION_ID
          })
        }
      >
        {t('settings.chat.permissionsAgentsLink', 'Settings → Agents')}
        <ChevronRight className="size-3.5" />
      </Button>
    ) : (
      <AgentPermissionDefaultSelect
        settings={settings}
        choice={settings.agentPermissionDefault}
        disabled={!supported}
        labelId={labelId}
      />
    )
  return (
    <SearchableSetting
      {...entry}
      id={entry.targetSectionId}
      forceVisible={forceVisible}
      className="max-w-none"
    >
      <SettingsRow
        label={entry.title}
        labelId={labelId}
        description={entry.description}
        control={control}
      />
    </SearchableSetting>
  )
}

function AgentPermissionDefaultSelect({
  settings,
  choice,
  disabled,
  labelId
}: {
  settings: GlobalSettings
  choice: AgentPermissionChoice
  disabled: boolean
  labelId: string
}): React.JSX.Element {
  const t = useTranslate()
  const { mutate } = useLocalAgentLaunchMutations(settings)
  return (
    <Select
      value={choice}
      disabled={disabled}
      onValueChange={(next) => {
        if (isAgentPermissionChoice(next)) {
          // The mutation already reports a failed save.
          void mutate({ type: 'permission', choice: next }).catch(() => {})
        }
      }}
    >
      <SelectTrigger aria-labelledby={labelId}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent align="end">
        {AGENT_PERMISSION_CHOICES.map((option) => (
          <SelectItem key={option} value={option}>
            {agentPermissionChoiceLabel(option, null, t)}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

/** The permission each agent's new chats start in. */
export function ChatAgentPermissionList({
  settings,
  forceVisible
}: Pick<ChatPermissionSettingProps, 'settings' | 'forceVisible'>): React.JSX.Element | null {
  const t = useTranslate()
  const { capability, settings: permissionSettings } = useChatPermissionSettings(settings)
  if (settings.nativeChatPermissionMode === undefined || capability === 'unsupported') {
    return null
  }
  const entry = getChatAgentSettingsEntriesByKey().permissionsByAgent
  return (
    <SearchableSetting
      {...entry}
      id={entry.targetSectionId}
      forceVisible={forceVisible}
      className="max-w-none"
    >
      <SettingsRow label={entry.title} description={entry.description} control={null} />
      <SettingsGroupNestedRows>
        {PERMISSION_CHOICE_AGENTS.filter((agent) => agentChatPermissionModes(agent)).map(
          (agent) => {
            const mode =
              capability === 'supported' && permissionSettings
                ? newChatPermissionModeForSettings(agent, permissionSettings)
                : undefined
            return (
              <SettingsRow
                key={agent}
                label={TUI_AGENT_DISPLAY_NAMES[agent]}
                control={
                  <span className="text-xs text-muted-foreground">
                    {mode === undefined
                      ? '—'
                      : mode === 'own'
                        ? t('settings.agents.permissionOwnShort', 'Own settings')
                        : mode
                          ? nativeChatPermissionModeLabel(mode, t)
                          : ''}
                  </span>
                }
              />
            )
          }
        )}
      </SettingsGroupNestedRows>
    </SearchableSetting>
  )
}
