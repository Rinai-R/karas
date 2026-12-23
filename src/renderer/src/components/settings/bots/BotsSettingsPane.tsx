import { useId, type ReactNode } from 'react'
import { ArrowUpRight } from 'lucide-react'
import { BotAvatar } from '@/components/bots/BotAvatar'
import { botAgentLabel } from '@/components/bots/bot-presentation'
import { openBotSettingsPage } from '@/components/bots/bot-settings-open'
import { Button } from '@/components/ui/button'
import { useHostBots } from '@/lib/bot-catalog'
import { appStoreActions } from '@/store/actions'
import type { ExecutionHostId } from '../../../../../shared/execution-host/execution-host'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { botQueueFollowUps } from '../../../../../shared/bots/bot-follow-up-behavior'
import { KARAS_CLOUD_TEAM_POLICY_FLAGS } from '../../../../../shared/orca-profiles/orca-cloud-team-policy'
import { useTranslate } from '@/i18n/use-translate'
import { useOrcaTeamFeatureBlocked } from '@/lib/orca-team-policy'
import { useTeamSharingOffered } from '@/runtime/hosts/shared-bot-hosts/shared-bot-host-catalog'
import { runtimeTargetEnvironmentId } from '@/runtime/rpc/targets/runtime-client-target'
import { useAppStateValue } from '@/store/retained-views/app-state-view'
import {
  SettingsRow,
  SettingsSegmentedControl,
  SettingsSwitchRow
} from '../form-controls/SettingsFormControls'
import { SettingsNavigationRow } from '../form-controls/SettingsNavigationRow'
import type { SettingsHostScope } from '../host-scope/settings-host-scope'
import { matchesSettingsSearch } from '../search/settings-search'
import { SettingsGroup, SettingsGroupHeader } from '../section-layout/SettingsGroup'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { WorkspaceCleanupSettingsPane } from '../workspace-cleanup/WorkspaceCleanupSettingsPane'
import { getWorkspaceCleanupSettingsSearchParts } from '../workspace-cleanup/workspace-cleanup-settings-search'
import { useBotSettingsAccounts, useBotSettingsComputers } from './bot-settings-computers'
import { BotAccountGroup, BotComputerGroup } from './BotSettingsGroups'

/** Every bot and the triggers that start them; accounts, connectors and cleanup sit behind one disclosure. */
export function BotsSettingsPane({
  settings,
  updateSettings,
  updateCleanupSettings,
  cleanupHostScope,
  cleanupHostPicker
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  updateCleanupSettings: (updates: Partial<GlobalSettings>) => Promise<void> | void
  cleanupHostScope: SettingsHostScope
  cleanupHostPicker?: ReactNode
}): React.JSX.Element {
  const t = useTranslate()
  const busyLabelId = useId()
  const computers = useBotSettingsComputers()
  const accounts = useBotSettingsAccounts(computers)
  const blocked = useOrcaTeamFeatureBlocked(KARAS_CLOUD_TEAM_POLICY_FLAGS.bots)
  const enabled = !blocked && settings.botsEnabled !== false
  const sharingOffered = useTeamSharingOffered()
  const query = useAppStateValue((state) => state.settingsSearchQuery)
  const showCleanup = matchesSettingsSearch(query, [
    getWorkspaceCleanupSettingsSearchParts().botWorkspaces
  ])
  const searching = query.trim() !== ''
  const moreTitle = t('settings.pages.bots.more', 'Connections and cleanup')
  const hasRemoteBots = computers.some((computer) => !computer.local)
  return (
    <>
      <SettingsGroup title={t('settings.pages.bots.mine', 'My bots')}>
        <SettingsSwitchRow
          label={t('settings.bots.enable', 'Enable bots')}
          description={
            blocked
              ? t('settings.bots.teamDisabled', 'Bots are turned off by your team.')
              : undefined
          }
          checked={enabled}
          disabled={blocked}
          onChange={() => updateSettings({ botsEnabled: !enabled })}
        />
        {enabled
          ? computers.map((computer) => (
              <ComputerBotRows
                key={computer.hostId}
                hostId={computer.hostId}
                hostName={hasRemoteBots ? computer.name : null}
              />
            ))
          : null}
        {enabled ? (
          <SettingsRow
            label={t('settings.pages.bots.busy', 'New messages while busy')}
            labelId={busyLabelId}
            control={
              <SettingsSegmentedControl
                value={botQueueFollowUps(settings) ? 'queue' : 'steer'}
                onChange={(botFollowUps) => updateSettings({ botFollowUps })}
                ariaLabelledBy={busyLabelId}
                size="sm"
                options={[
                  { value: 'steer', label: t('settings.pages.bots.steer', 'Steer') },
                  { value: 'queue', label: t('settings.pages.bots.queue', 'Queue') }
                ]}
              />
            }
          />
        ) : null}
      </SettingsGroup>
      <SettingsGroup
        id="bot-triggers"
        title={t('auto.hooks.useSettingsNavigationMetadata.automationsTitle', 'Triggers')}
      >
        <SettingsRow
          label={t('settings.pages.bots.manageTriggers', 'Manage triggers')}
          description={t(
            'settings.pages.bots.manageTriggersDescription',
            'Run a bot on a schedule or in response to an event.'
          )}
          control={
            <Button
              variant="ghost-muted-inset"
              size="sm"
              onClick={() => appStoreActions.openAutomationsPage()}
            >
              {t('settings.pages.bots.openTriggers', 'Open')}
              <ArrowUpRight />
            </Button>
          }
        />
        <SettingsSwitchRow
          label={t('auto.components.settings.automations.d92f253d2d', 'Show Triggers button')}
          checked={settings.showAutomationsButton !== false}
          onChange={() =>
            updateSettings({ showAutomationsButton: settings.showAutomationsButton === false })
          }
        />
      </SettingsGroup>
      {enabled || showCleanup ? (
        <SettingsGroup>
          <SettingsGroupDisclosure label={moreTitle} forceOpen={searching && showCleanup} flush>
            {enabled ? (
              <>
                <SettingsSwitchRow
                  label={t('settings.bots.askAgentSwitch', 'Ask before switching a bot’s agent')}
                  description={t(
                    'settings.bots.askAgentSwitchDescription',
                    'Confirm before switching the agent in a bot’s Home Chat, which also changes the bot’s default agent.'
                  )}
                  checked={!settings.skipBotAgentSwitchConfirm}
                  onChange={() =>
                    updateSettings({
                      skipBotAgentSwitchConfirm: !settings.skipBotAgentSwitchConfirm
                    })
                  }
                />
                {sharingOffered ? (
                  <SettingsSwitchRow
                    label={t('settings.bots.askRemoveAccess', 'Ask before removing access')}
                    description={t(
                      'settings.bots.askRemoveAccessDescription',
                      'Confirm before someone you shared a bot with loses access.'
                    )}
                    checked={!settings.skipRemoveAccessConfirm}
                    onChange={() =>
                      updateSettings({ skipRemoveAccessConfirm: !settings.skipRemoveAccessConfirm })
                    }
                  />
                ) : null}
              </>
            ) : null}
            {showCleanup ? (
              <div className="space-y-3 border-t border-border py-5">
                <SettingsGroupHeader
                  title={t(
                    'components.settings.workspaceCleanup.automatic.title',
                    'Automatic cleanup'
                  )}
                  action={cleanupHostPicker}
                  wrapAction
                />
                <WorkspaceCleanupSettingsPane
                  key={runtimeTargetEnvironmentId(cleanupHostScope.target) ?? 'local'}
                  hostScope={cleanupHostScope}
                  settings={settings}
                  updateSettings={updateCleanupSettings}
                  botRuleOnly
                />
              </div>
            ) : null}
            {enabled ? (
              <div className="space-y-6 border-t border-border pt-5 pb-3">
                {accounts.map((account) => (
                  <BotAccountGroup key={account.email ?? ''} account={account} />
                ))}
                {computers.map((computer) => (
                  <BotComputerGroup key={computer.hostId} computer={computer} />
                ))}
              </div>
            ) : null}
          </SettingsGroupDisclosure>
        </SettingsGroup>
      ) : null}
    </>
  )
}

function ComputerBotRows({
  hostId,
  hostName
}: {
  hostId: ExecutionHostId
  /** Names the computer once bots live on more than one. */
  hostName: string | null
}): React.JSX.Element {
  const t = useTranslate()
  const bots = useHostBots(hostId)
  return (
    <>
      {bots.map((bot) => (
        <SettingsNavigationRow
          key={bot.id}
          icon={<BotAvatar bot={bot} className="size-6 rounded-md text-xs" />}
          title={bot.name}
          value={[
            botAgentLabel(bot.agent),
            ...(bot.paused ? [t('bots.settingsPage.paused', 'Paused')] : []),
            ...(hostName ? [hostName] : [])
          ].join(' · ')}
          onClick={() => openBotSettingsPage(bot)}
        />
      ))}
    </>
  )
}
