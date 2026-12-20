import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useCallback, useRef, useState, type ReactNode } from 'react'
import type { DeviceStore } from '../device-store/device-store-contract'
import { MobileNativeChatBackdrop } from '../session/native-chat/MobileNativeChatBackdrop'
import { useOpenBotHome } from '../bots/use-open-bot-home'
import type { PhoneBot } from '../bots/host-bots-operations'
import { AutomationHeaderButton, type AutomationHeaderBar } from './AutomationControls'
import { AutomationRunScreen } from './AutomationRunScreen'
import { useOpenMobileAutomations } from './use-open-mobile-automations'
import { hostStackRouteHref } from '../navigation/host-stack-navigation'
import { useFocusEffect, useLocalSearchParams } from 'expo-router'
import { View } from 'react-native'
import { normalizeExecutionHostId } from '../../../src/shared/execution-host/execution-host'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { firstParam } from '../navigation/route-param-reader'
import { HostUpdateServerContext } from '../host-update-notice/HostUpdateNotice'
import { useRouteHandoff } from '../navigation/route-handoff'
import { useHostClient } from '../transport/connection/host-client-hooks'
import { useHostDisplay } from '../host-descriptors/use-host-display'
import { useHostProfile } from '../host-catalog/use-host-profile'
import { useHostProtocolGates } from '../components/host-connection/host-protocol-gates-context'
import { NavBar, NavBarTitleButton } from '../components/nav-bar/NavBar'
import { PickerModal, type PickerOption } from '../components/sheets/PickerModal'
import { useBottomDrawerFollowUp } from '../components/bottom-drawer/use-bottom-drawer-follow-up'
import { useReachableServerClients } from '../worktree/execution-hosts/use-reachable-server-clients'
import { useAutomationServer } from './use-automation-server'
import { AutomationManager } from './AutomationManager'
import { leaveThrough, type AutomationLeaveGuard } from './AutomationEditorNavigation'
import { automationStylesSheet } from './automation-styles'
import { useThemedStyles } from '../theme/themed-styles'

export function MobileAutomationsScreen(props: { draftStore?: DeviceStore }) {
  const styles = useThemedStyles(automationStylesSheet)
  const t = useMobileTranslation()
  const params = useLocalSearchParams<{
    hostId?: string | string[]
    new?: string | string[]
    automation?: string | string[]
    run?: string | string[]
    server?: string | string[]
  }>()
  const hostId = firstParam(params.hostId)
  // Spent once the user picks another host, so switching back doesn't reopen the editor.
  const [creating, setCreating] = useState(firstParam(params.new) === '1')
  const [opening, setOpening] = useState(firstParam(params.automation) || undefined)
  const runId = firstParam(params.run)
  const openAutomations = useOpenMobileAutomations()
  const openBot = useOpenBotHome()
  const { client } = useHostClient(hostId)
  const { hostCapabilities } = useHostProtocolGates()
  const { servers, serverClients } = useReachableServerClients(client, hostCapabilities)
  const host = useHostProfile(hostId)
  const hostTitle = useHostDisplay(host).title
  const [authority, setAuthority] = useState(firstParam(params.server) || 'paired')
  const [pickingHost, setPickingHost] = useState(false)
  const leaveGuard = useRef<AutomationLeaveGuard | null>(null)
  // A discard prompt may follow, so switch once the picker's sheet is gone.
  const hostPicker = useBottomDrawerFollowUp(() => setPickingHost(false))
  const automationServer = useAutomationServer({
    client,
    hostCapabilities,
    authority,
    listed: servers,
    listedClients: serverClients
  })
  const selected = automationServer.server
  const selectedClient = authority === 'paired' ? client : automationServer.client
  const router = useRouteHandoff()
  const insets = useSafeAreaInsets()
  const hostOptions: PickerOption[] = [
    {
      value: 'paired',
      label: (host && hostTitle) || t('automations.mobile.pairedHost', 'Paired host')
    },
    ...(authority !== 'paired' && !selected
      ? [
          {
            value: authority,
            label: t(
              'automations.mobile.selectedServerUnavailable',
              'Selected server (unavailable)'
            ),
            disabled: true
          }
        ]
      : []),
    ...[...(automationServer.hidden && selected ? [selected] : []), ...(servers ?? [])].map(
      (server) => ({
        value: server.hostId,
        label: server.label,
        subtitle:
          server.relay === 'ready' ? undefined : t('automations.mobile.unavailable', 'Unavailable'),
        disabled: server.relay !== 'ready'
      })
    )
  ]
  const title = t('automations.mobile.automations', 'Automations')
  // Keep the subtitle line blank, not generic, until the paired host's name loads.
  const hostLabel =
    authority === 'paired'
      ? host
        ? hostTitle
        : ''
      : hostOptions.find((option) => option.value === authority)?.label
  const executionHost =
    authority === 'paired' ? undefined : (normalizeExecutionHostId(authority) ?? undefined)
  // A Run now reply or bot lookup can finish after Back, while the route is sliding away.
  const focused = useRef(true)
  useFocusEffect(
    useCallback(() => {
      focused.current = true
      return () => {
        focused.current = false
      }
    }, [])
  )
  const onOpenBot = (bot: PhoneBot) =>
    openBot({ pairedHostId: hostId, executionHost: executionHost ?? 'local' }, bot, {
      current: () => focused.current
    })
  const back = () => {
    focused.current = false
    router.back()
  }
  const pageHeader = (bar: AutomationHeaderBar): ReactNode =>
    bar.page ? (
      <NavBar
        actionFrameSize={44}
        actionCount={1}
        actionInset={18}
        leading={<AutomationHeaderButton action="back" onPress={bar.page.onBack} />}
        title={bar.page.title}
        trailing={bar.trailing}
      />
    ) : null
  return (
    <View style={[styles.screen, { paddingTop: insets.top, paddingBottom: insets.bottom }]}>
      <MobileNativeChatBackdrop />
      {/* A selected server is named in its update notices; its computer updates it. */}
      <HostUpdateServerContext.Provider
        value={authority === 'paired' ? undefined : selected?.label}
      >
        {opening && runId ? (
          <AutomationRunScreen
            client={selectedClient}
            hostId={hostId}
            hostLabel={hostLabel ?? ''}
            executionHost={executionHost}
            automationId={opening}
            runId={runId}
            onBack={back}
            onOpenBot={onOpenBot}
            header={pageHeader}
          />
        ) : (
          <AutomationManager
            key={`${hostId}:${authority}`}
            hostId={hostId}
            hostLabel={hostLabel ?? ''}
            client={selectedClient}
            startInEditor={creating}
            startOnAutomation={opening}
            leaveGuard={leaveGuard}
            draftStore={props.draftStore}
            executionHost={executionHost}
            onExit={back}
            onOpenBot={onOpenBot}
            onOpenHost={
              authority === 'paired'
                ? () =>
                    router.push(hostStackRouteHref({ name: '[hostId]/edit', params: { hostId } }))
                : undefined
            }
            onOpenRun={
              props.draftStore
                ? (run, scope) => {
                    if (focused.current) {
                      openAutomations(hostId, { run, scope, server: executionHost })
                    }
                  }
                : undefined
            }
            renderHeader={(tabs, bar) =>
              bar.page ? (
                pageHeader(bar)
              ) : (
                <NavBar
                  actionFrameSize={44}
                  actionCount={1}
                  actionInset={18}
                  leading={<AutomationHeaderButton action="back" onPress={back} />}
                  title={title}
                  subtitle={hostLabel}
                  center={
                    hostOptions.length > 1 ? (
                      <NavBarTitleButton
                        title={title}
                        subtitle={hostLabel}
                        onPress={() => setPickingHost(true)}
                        accessibilityLabel={t(
                          'automations.mobile.chooseHost',
                          'Automations on {{host}}, choose another host',
                          { host: hostLabel }
                        )}
                      />
                    ) : undefined
                  }
                  trailing={bar.trailing}
                  accessory={tabs}
                />
              )
            }
          />
        )}
      </HostUpdateServerContext.Provider>
      <PickerModal
        visible={pickingHost}
        title={t('automations.mobile.host', 'Host')}
        options={hostOptions}
        selected={authority}
        onSelect={(next) => {
          if (next !== authority) {
            hostPicker.closeThen(() =>
              leaveThrough(leaveGuard, () => {
                setCreating(false)
                setOpening(undefined)
                setAuthority(next)
              })
            )
          }
        }}
        {...hostPicker.drawerProps}
        searchable={hostOptions.length > 6}
      />
    </View>
  )
}
