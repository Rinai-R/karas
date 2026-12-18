import type { Translate } from '../i18n/mobile-i18n'
import { intlLocaleFor } from '../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../i18n/use-mobile-translation'
import {
  automationRunEventSourceKey,
  sayAutomationRunEnglish
} from '../../../src/shared/automations/automation-run-row-words'
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { ScrollView, Text, View, type HostInstance } from 'react-native'
import { Copy, Ellipsis } from 'lucide-react-native'
import { chatPaneKey } from '../../../src/shared/agent-session/view/chat-pane-address'
import { AutomationAction, AutomationRunIcon } from './AutomationPresentation'
import type { ExecutionHostId } from '../../../src/shared/execution-host/execution-host'
import { getAutomationRunContent } from '../../../src/shared/automations/history/automation-run-content'
import { mobileSessionRouteTarget } from '../session/mobile-session-route'
import { hostStackRouteHref } from '../navigation/host-stack-navigation'
import { useRouteHandoff } from '../navigation/route-handoff'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { ListGroup, ListRow, SectionHeader } from '../components/list/ListGroup'
import { NavBarButton } from '../components/nav-bar/NavBarButton'
import { PullDownMenu } from '../components/nav-bar/PullDownMenu'
import { TransientToast } from '../components/feedback/TransientToast'
import { useClipboardWriter } from '../platform/clipboard/clipboard'
import { SettingsNote, SettingsSection } from '../settings/settings-screen-frame'
import type { AutomationHeaderBar } from './AutomationControls'
import { mobileUsageLimitClock } from '../bots/mobile-usage-limit-copy'
import { automationRunErrorText, automationRunStatusLabel } from './automation-run-presentation'
import { canOpenAutomationRunAgent } from './automation-run-agent'
import type { MobileAutomationRun } from './automation-reply-schema'
import type { AutomationRunObservation } from './use-automation-runs'
import { useFullAutomationRun } from './use-full-automation-run'
import { automationStylesSheet as stylesSheet } from './automation-styles'
import { useThemedStyles } from '../theme/themed-styles'
import {
  nativeChatFontScale,
  useNativeChatTextSettingsFollowingShell
} from '../session/native-chat/preferences/native-chat-text-settings'
import { scaledType } from '../session/native-chat/transcript/messages/mobile-native-chat-message-styles'

export function AutomationRunDetails(props: {
  run: MobileAutomationRun
  client: RpcClient | null
  hostId: string
  executionHost?: ExecutionHostId
  connected: boolean
  hostLabel: string
  onOpenBot?: () => void
  history: Pick<AutomationRunObservation, 'scope' | 'error' | 'unavailable' | 'selected'>
  /** The page's offline and failure notes, above the run. */
  notes: ReactNode
  toast: string | null
}) {
  const styles = useThemedStyles(stylesSheet)
  const t = useMobileTranslation()
  const intlLocale = intlLocaleFor(useMobileUiLocale())
  const outputFontScale = nativeChatFontScale(useNativeChatTextSettingsFollowingShell().size)
  // Read once, as the row that opened the page just did; a clock here would wake every minute for a label
  // that changes about once a day.
  const [openedAt] = useState(() => Date.now())
  const history = props.history
  const full = useFullAutomationRun(
    props.client,
    props.connected,
    history.selected ?? props.run,
    history.scope
  )
  const run = full.run
  const runError = automationRunErrorText(run, t)
  const [opening, setOpening] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const router = useRouteHandoff()
  const mounted = useRef(false)
  const epoch = useRef(0)
  const latest = useRef(props)
  useLayoutEffect(() => {
    latest.current = props
  }, [props])
  useEffect(() => {
    mounted.current = true
    const changed = () => {
      epoch.current++
      setOpening(false)
    }
    changed()
    const stop = props.client?.onStateChange(changed)
    return () => {
      mounted.current = false
      epoch.current++
      stop?.()
    }
  }, [props.client, props.hostId, props.executionHost])
  async function openAgent() {
    if (!props.client || opening) {
      return
    }
    setOpening(true)
    setError(null)
    const client = props.client
    const generation = client.getGeneration?.()
    const at = epoch.current
    const current = () =>
      mounted.current &&
      at === epoch.current &&
      client === latest.current.client &&
      props.hostId === latest.current.hostId &&
      props.executionHost === latest.current.executionHost &&
      generation === client.getGeneration?.() &&
      client.getState() === 'connected'
    try {
      const found = await canOpenAutomationRunAgent(client, run)
      if (!current()) {
        return
      }
      if (found === 'unverifiable') {
        setError(
          t(
            'automations.mobile.couldNotVerifyTheOriginalAgentPaneReconnectAndTryAgain',
            'Could not verify the original agent pane. Reconnect and try again.'
          )
        )
        return
      }
      if (found !== 'available' || !run.workspaceId || !run.terminalPaneKey) {
        setError(
          t(
            'automations.mobile.theOriginalAgentPaneIsNoLongerAvailableToOpenSavedOutputRemainsHere',
            'The original agent pane is no longer available to open. Saved output remains here.'
          )
        )
        return
      }
      router.push(
        hostStackRouteHref(
          mobileSessionRouteTarget({
            hostId: props.hostId,
            worktreeId: run.workspaceId,
            paneKey: run.terminalPaneKey,
            name: run.workspaceDisplayName ?? run.title,
            executionHost: props.executionHost
          })
        )
      )
    } catch {
      if (current()) {
        setError(
          t(
            'automations.mobile.couldNotVerifyTheOriginalAgentPaneReconnectAndTryAgain',
            'Could not verify the original agent pane. Reconnect and try again.'
          )
        )
      }
    } finally {
      if (current()) {
        setOpening(false)
      }
    }
  }
  const trigger =
    run.trigger === 'manual'
      ? t('automations.mobile.runNow', 'Run now')
      : run.trigger === 'event'
        ? sayAutomationRunEnglish(automationRunEventSourceKey(run))
        : t('automations.mobile.schedule', 'Schedule')
  const workspace = run.workspaceDisplayName ?? run.runContext?.path ?? run.workspaceId
  // Only a cut output earns a line; when it was captured adds nothing the run's time doesn't say.
  const truncated = run.outputSnapshot?.truncated
    ? t('automations.mobile.outputTruncated', 'Output truncated by host')
    : null
  // A run that failed before any output says why once, under its facts.
  const output = getAutomationRunContent(
    { ...run, error: runError },
    t('automations.mobile.noOutput', 'No output content available.')
  )
  const workspaceId = run.workspaceId
  const chatId = run.chatSessionId
  const openChat =
    chatId && workspaceId
      ? () =>
          router.push(
            hostStackRouteHref(
              mobileSessionRouteTarget({
                hostId: props.hostId,
                worktreeId: workspaceId,
                paneKey: chatPaneKey(chatId),
                name: run.workspaceDisplayName ?? run.title,
                executionHost: props.executionHost
              })
            )
          )
      : props.onOpenBot
  const canOpenPane = !!(run.terminalPaneKey && workspaceId)
  const time = mobileUsageLimitClock(run.startedAt ?? run.scheduledFor, openedAt, intlLocale)
  const status = automationRunStatusLabel(run.status, t)
  return (
    <>
      <ScrollView style={styles.screen} contentContainerStyle={styles.grouped}>
        {props.notes}
        {history.error ? <SettingsNote error>{history.error}</SettingsNote> : null}
        {history.unavailable ? (
          <SettingsNote>
            {t(
              'automations.mobile.runNoLongerRetained',
              'This run is no longer in the host’s history.'
            )}
          </SettingsNote>
        ) : null}
        <Text accessibilityRole="header" selectable style={styles.hero}>
          {run.title}
        </Text>
        <Text selectable style={styles.note}>
          {[time, props.hostLabel].filter(Boolean).join(' · ')}
        </Text>
        <SectionHeader title={t('automations.mobile.result', 'Result')} />
        <ListGroup>
          <ListRow
            leading={<AutomationRunIcon run={run} />}
            title={status}
            emphasis="content"
            wrapTitle
            detail={
              <Text
                selectable
                style={[
                  styles.output,
                  scaledType(13, outputFontScale, 6),
                  output === runError && styles.warning
                ]}
              >
                {output}
              </Text>
            }
          />
        </ListGroup>
        {runError && runError !== output ? <SettingsNote error>{runError}</SettingsNote> : null}
        {full.failed ? (
          <>
            <SettingsNote error>
              {t('automations.mobile.fullOutputUnavailable', "Couldn't load the full output.")}
            </SettingsNote>
            <SettingsSection>
              <ListRow
                title={t('automations.mobile.retryFullOutput', 'Retry')}
                accent
                disabled={!props.connected}
                onPress={full.retry}
              />
            </SettingsSection>
          </>
        ) : truncated ? (
          <SettingsNote>{truncated}</SettingsNote>
        ) : null}
        {error ? <SettingsNote error>{error}</SettingsNote> : null}
        {openChat || canOpenPane ? (
          <View style={styles.actions}>
            <AutomationAction
              label={
                props.onOpenBot
                  ? t('automations.mobile.viewBotChat', 'View bot chat')
                  : t('automations.mobile.openAgent', 'Open agent')
              }
              busy={opening}
              disabled={!props.connected}
              onPress={openChat ?? (() => void openAgent())}
            />
          </View>
        ) : null}
        <SettingsSection>
          <ListRow title={t('automations.mobile.trigger', 'Trigger')} value={trigger} />
          {workspace ? (
            <ListRow title={t('automations.mobile.workspace', 'Workspace')} value={workspace} />
          ) : null}
        </SettingsSection>
      </ScrollView>
      <TransientToast message={props.toast} bottomInset={0} />
    </>
  )
}

export function automationRunBar(
  run: MobileAutomationRun,
  onBack: () => void,
  showToast: (message: string) => void,
  t: Translate
): AutomationHeaderBar {
  return {
    page: { title: t('automations.mobile.runRecord', 'Run details'), onBack },
    trailing: <AutomationRunMenu runId={run.id} showToast={showToast} />
  }
}

function AutomationRunMenu(props: { runId: string; showToast: (message: string) => void }) {
  const t = useMobileTranslation()
  const clipboard = useClipboardWriter()
  const [open, setOpen] = useState(false)
  const anchor = useRef<HostInstance>(null)
  return (
    <>
      <NavBarButton
        ref={anchor}
        icon={Ellipsis}
        accessibilityLabel={t('automations.mobile.moreActions', 'More actions')}
        onPress={() => setOpen(true)}
      />
      <PullDownMenu
        visible={open}
        anchorRef={anchor}
        onClose={() => setOpen(false)}
        groups={[
          [
            {
              label: t('automations.mobile.copyRunId', 'Copy run ID'),
              icon: Copy,
              onPress: () =>
                void clipboard.writeText(props.runId).then(
                  () => props.showToast(t('common.copied', 'Copied')),
                  () => props.showToast(t('automations.mobile.copyFailed', 'Couldn’t copy'))
                )
            }
          ]
        ]}
      />
    </>
  )
}
