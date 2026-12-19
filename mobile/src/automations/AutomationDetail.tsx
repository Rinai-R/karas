import { automationOrphanIssueText } from './automation-orphan-issue-copy'
import type { Translate } from '../i18n/mobile-i18n'
import { intlLocaleFor } from '../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../i18n/use-mobile-translation'
import { useThemedStyles } from '../theme/themed-styles'
import { useEffect, useRef, useState } from 'react'
import { Text, View, type HostInstance } from 'react-native'
import {
  Bot,
  CalendarClock,
  Ellipsis,
  Folder,
  History,
  Laptop,
  PanelsTopLeft,
  Pencil,
  Trash2,
  Zap
} from 'lucide-react-native'
import { MobileBotAvatar } from '../bots/MobileBotAvatar'
import { mobileBotAvatarSource } from '../bots/host-bot-row-facts'
import type { PhoneBot } from '../bots/host-bots-operations'
import { AutomationAction, AutomationIcon } from './AutomationPresentation'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import {
  loadAutomationTargets,
  automationSetupKey,
  workspaceMatchesSetup,
  type AutomationTargets
} from './automation-target-inventory'
import { MobileSwitch } from '../components/controls/MobileSwitch'
import { MobileAgentIcon } from '../components/icons/MobileAgentIcon'
import { ListGroup, ListRow } from '../components/list/ListGroup'
import type { AutomationHeaderBar } from './AutomationControls'
import { automationNextRunShortLabel } from './automation-next-run-label'
import { NavBarButton } from '../components/nav-bar/NavBarButton'
import { PullDownMenu } from '../components/nav-bar/PullDownMenu'
import { ConfirmModal } from '../components/sheets/ConfirmModal'
import { useMobilePendingControl } from '../components/controls/use-mobile-pending-control'
import { SettingsNote } from '../settings/settings-screen-frame'
import { automationScheduleText } from './automation-schedule-label'
import { mobileTuiAgentLabel } from '../agents/mobile-tui-agents'
import type { MobileAutomationRow } from './automation-reply-schema'
import type { AutomationEditorSection } from './AutomationEditor'
import { automationStylesSheet } from './automation-styles'

export function AutomationDetail(props: {
  row: MobileAutomationRow
  client: RpcClient | null
  disabled: boolean
  projectName: string | undefined
  hostLabel: string
  bot?: PhoneBot
  onOpenBot?: () => void
  onOpenHost?: () => void
  onToggle: (enabled: boolean) => void
  /** Opens the editor on the section a row shows. */
  onEdit: (section: AutomationEditorSection) => void
}) {
  const t = useMobileTranslation()
  const intlLocale = intlLocaleFor(useMobileUiLocale())
  const { automation, item } = props.row
  const styles = useThemedStyles(automationStylesSheet)
  const client = automation.bot ? null : props.client
  const [inventory, setInventory] = useState<{
    client: RpcClient
    generation: number | undefined
    targets: AutomationTargets
  } | null>(null)
  useEffect(() => {
    if (!client) {
      return
    }
    let active = true
    let readId = 0
    const refresh = () => {
      const id = ++readId
      setInventory(null)
      if (client.getState() !== 'connected') {
        return
      }
      const generation = client.getGeneration?.()
      const current = () =>
        active &&
        id === readId &&
        generation === client.getGeneration?.() &&
        client.getState() === 'connected'
      void loadAutomationTargets(client)
        .then((targets) => {
          if (current()) {
            setInventory({ client, generation, targets })
          }
        })
        .catch(() => {
          if (current()) {
            setInventory(null)
          }
        })
    }
    refresh()
    const stop = client.onStateChange(refresh)
    return () => {
      active = false
      stop()
    }
  }, [client])
  const targets =
    inventory?.client === client &&
    inventory?.generation === client?.getGeneration?.() &&
    client?.getState() === 'connected'
      ? inventory?.targets
      : undefined
  const owner = item.selector
  const hostId =
    owner.kind === 'self' ? 'local' : owner.kind === 'ssh' ? `ssh:${owner.targetId}` : null
  const registered =
    owner.kind === 'self' ||
    (owner.kind === 'ssh' &&
      targets?.sshTargets.some(
        (target) => target.id === owner.targetId && target.generation === owner.targetGeneration
      ))
  const context = automation.runContext
  const setups = registered
    ? (targets?.setups.filter(
        (entry) =>
          entry.hostId === hostId &&
          (context
            ? entry.projectId === context.projectId &&
              automationSetupKey(entry) ===
                automationSetupKey({ ...context, id: context.projectHostSetupId })
            : entry.repoId === automation.projectId)
      ) ?? [])
    : []
  const setup = setups.length === 1 ? setups[0] : undefined
  const workspaces =
    setup &&
    targets &&
    !targets.coverage.truncated &&
    targets.coverage.hostScope.hostIds.includes(setup.hostId) &&
    !targets.coverage.hostScope.omittedHostIds.includes(setup.hostId)
      ? targets.workspaces.filter(
          (entry) =>
            entry.worktreeId === automation.workspaceId && workspaceMatchesSetup(entry, setup)
        )
      : []
  const workspace = workspaces.length === 1 ? workspaces[0] : undefined
  const unavailable = t('automations.mobile.unavailable', 'Unavailable')
  const editable = !props.disabled && item.selector.kind !== 'orphan'
  const drill = (section: AutomationEditorSection) =>
    editable ? { navigates: true, onPress: () => props.onEdit(section) } : {}
  const computer =
    owner.kind === 'ssh'
      ? targets?.sshTargets.find(
          (target) => target.id === owner.targetId && target.generation === owner.targetGeneration
        )?.label
      : props.hostLabel
  const openComputer = owner.kind === 'self' ? props.onOpenHost : undefined
  const schedule = automationScheduleText(automation, t, intlLocale)
  return (
    <>
      <Text accessibilityRole="header" selectable style={styles.hero}>
        {automation.name}
      </Text>
      <Text style={styles.note} selectable>
        {automation.prompt}
      </Text>
      {owner.kind === 'orphan' ? (
        <SettingsNote error>{automationOrphanIssueText(owner.issue, t)}</SettingsNote>
      ) : null}
      <ListGroup style={styles.facts} separatorInset={58}>
        <ListRow
          leading={<AutomationIcon icon={Zap} />}
          title={t('automations.mobile.enableTask', 'Enable automation')}
          accessory={
            <MobileSwitch
              accessibilityLabel={t(
                'automations.mobile.runOnSchedule',
                'Run {{name}} on schedule',
                {
                  name: automation.name
                }
              )}
              value={automation.enabled}
              onValueChange={props.onToggle}
              disabled={props.disabled}
            />
          }
        />
        <ListRow
          leading={<AutomationIcon icon={CalendarClock} />}
          title={t('automations.mobile.runTime', 'Run time')}
          value={schedule}
          accessibilityLabel={`${schedule}, ${automationNextRunShortLabel(automation, t, intlLocale)}`}
          {...drill('when')}
        />
        {automation.bot ? (
          <ListRow
            leading={
              props.bot ? (
                <MobileBotAvatar avatar={mobileBotAvatarSource(props.bot)} size={30} circular />
              ) : (
                <AutomationIcon icon={Bot} />
              )
            }
            title={t('automations.mobile.runAsBot', 'Run as bot')}
            value={props.bot?.name ?? unavailable}
            onPress={props.onOpenBot}
            navigates={!!props.onOpenBot}
          />
        ) : (
          <ListRow
            leading={<MobileAgentIcon agentId={automation.agentId} size={30} />}
            title={t('automations.mobile.agent', 'Agent')}
            value={mobileTuiAgentLabel(automation.agentId)}
            {...drill('where')}
          />
        )}
        <ListRow
          leading={<AutomationIcon icon={Laptop} />}
          title={t('automations.mobile.computer', 'Computer')}
          value={computer || unavailable}
          navigates={!!openComputer}
          onPress={openComputer}
        />
        {!automation.bot ? (
          <ListRow
            leading={<AutomationIcon icon={Folder} />}
            title={t('automations.mobile.project', 'Project')}
            value={props.projectName ?? setup?.label ?? unavailable}
            {...drill('where')}
          />
        ) : null}
        {!automation.bot ? (
          <ListRow
            leading={<AutomationIcon icon={PanelsTopLeft} />}
            title={t('automations.mobile.workspace', 'Workspace')}
            value={
              automation.workspaceMode === 'existing'
                ? workspace?.displayName || unavailable
                : t('automations.mobile.newEachRun', 'New each run')
            }
            {...drill('where')}
          />
        ) : null}
      </ListGroup>
    </>
  )
}

type DetailMenuActions = {
  disabled: boolean
  onEdit: () => void
  onRuns: () => void
  onDelete: () => void
}

export function automationDetailBar(
  row: MobileAutomationRow,
  onBack: () => void,
  actions: DetailMenuActions,
  t: Translate
): AutomationHeaderBar {
  return {
    page: {
      title: t('automations.mobile.details', 'Automation details'),
      onBack
    },
    trailing: <AutomationDetailMenu {...actions} name={row.automation.name} />
  }
}

/** The detail's ⋯ in the bar: Edit, All runs and Delete, which asks first. */
function AutomationDetailMenu(props: DetailMenuActions & { name: string }) {
  const t = useMobileTranslation()
  const [open, setOpen] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const anchor = useRef<HostInstance>(null)
  const styles = useThemedStyles(automationStylesSheet)
  return (
    <>
      <ConfirmModal
        visible={confirming}
        title={t('common.delete', 'Delete')}
        message={t(
          'automations.mobile.deleteRetained',
          'Delete “{{name}}” and its retained runs?',
          { name: props.name }
        )}
        confirmLabel={t('common.delete', 'Delete')}
        destructive
        onCancel={() => setConfirming(false)}
        onConfirm={() => {
          setConfirming(false)
          props.onDelete()
        }}
      />
      <View style={styles.headerButton}>
        <NavBarButton
          ref={anchor}
          icon={Ellipsis}
          accessibilityLabel={t('automations.mobile.moreActions', 'More actions')}
          onPress={() => setOpen(true)}
        />
      </View>
      <PullDownMenu
        visible={open}
        anchorRef={anchor}
        onClose={() => setOpen(false)}
        groups={[
          [
            {
              label: t('automations.mobile.edit', 'Edit'),
              icon: Pencil,
              disabled: props.disabled,
              onPress: props.onEdit
            },
            {
              label: t('automations.mobile.allRuns', 'All runs'),
              icon: History,
              onPress: props.onRuns
            }
          ],
          [
            {
              label: t('common.delete', 'Delete'),
              icon: Trash2,
              destructive: true,
              disabled: props.disabled,
              closeBeforePress: true,
              onPress: () => setConfirming(true)
            }
          ]
        ]}
      />
    </>
  )
}

export function AutomationRunNowBar(props: {
  disabled: boolean
  canRun: boolean
  onRun: () => Promise<boolean>
  onEdit: () => void
}) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(automationStylesSheet)
  const control = useMobilePendingControl<'run'>()
  return (
    <View style={styles.actions}>
      <AutomationAction
        primary
        label={t('automations.mobile.runNow', 'Run now')}
        busy={control.pending === 'run'}
        disabled={props.disabled || !props.canRun}
        onPress={() => void control.run('run', props.onRun)}
      />
      <AutomationAction
        label={t('automations.mobile.editTask', 'Edit task')}
        disabled={props.disabled}
        onPress={props.onEdit}
      />
    </View>
  )
}
