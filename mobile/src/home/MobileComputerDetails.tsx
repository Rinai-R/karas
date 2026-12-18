import {
  Activity,
  CalendarClock,
  Check,
  ChevronLeft,
  Ellipsis,
  Folder,
  Server,
  Wifi
} from 'lucide-react-native'
import { useState } from 'react'
import { ScrollView, Text, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { isTailscaleEndpoint } from '../../../src/shared/remote-runtime/remote-runtime-tailscale-hint'
import { botStatusLine, mobileBotAvatarSource } from '../bots/host-bot-row-facts'
import { MobileBotAvatar } from '../bots/MobileBotAvatar'
import { listedAgentVerdict, liveHostAgents } from '../agents/agent-list-rows'
import { agentListTitle } from '../agents/agent-list-row-text'
import { MotionPressable } from '../components/MotionPressable'
import { StatusDot } from '../components/feedback/StatusDot'
import { IconWell, LIST_WELL_INSET } from '../components/icons/IconWell'
import { ListGroup, ListRow, SectionHeader } from '../components/list/ListGroup'
import { NavBar } from '../components/nav-bar/NavBar'
import type { HostCatalogEntry } from '../host-catalog/host-profile'
import { useHostDisplay } from '../host-descriptors/use-host-display'
import { formatEventTime } from '../i18n/event-time-format'
import { getUiIntlLocale } from '../i18n/ui-intl-locale'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useResponsiveLayout } from '../layout/responsive-layout'
import { MobileNativeChatBackdrop } from '../session/native-chat/MobileNativeChatBackdrop'
import { useOpenMobileSession } from '../session/use-open-mobile-session'
import { layout, radii, spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import { isConnectionDialing, verdictDisplayLabel } from '../transport/connection/connection-health'
import { mobileConnectionPathLabel } from '../transport/connection/mobile-connection-path-label'
import { isRemoteConnectionPath } from '../transport/remote-link/path'
import type { MobileConnectionPath } from '../transport/connection/stable-logical-rpc-client'
import { skipsDirectEndpoint } from '../transport/connection/undialable-direct-endpoint'
import { hostEndpointLabel } from '../transport/hosts/host-endpoint-label'
import { agentDotState, agentStateLabel } from '../worktree/agent-lineage/agent-row-display'
import type { HomeBotRow } from './bots/home-bot-rows'
import { classifyHomeHostConnection } from './home-host-connection-projection'
import { MachineGlyph } from './MobileHomeDesktopRow'
import type { MobileHomeData } from './use-mobile-home-data'

export function MobileComputerDetails(props: {
  host: HostCatalogEntry
  data: MobileHomeData
  onBack: () => void
  onOpenBot: (row: HomeBotRow) => void
  onMore: () => void
  onReconnect?: () => void
  onPair: () => void
  onRemove: () => void
}) {
  const { host, data } = props
  const t = useMobileTranslation()
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const insets = useSafeAreaInsets()
  const { contentMaxWidth, isWideLayout } = useResponsiveLayout()
  const openSession = useOpenMobileSession()
  const [workersExpanded, setWorkersExpanded] = useState(false)
  const display = useHostDisplay(host)
  const { state, verdict } = classifyHomeHostConnection(host, data, t)
  const connection = data.hostConnections[host.id]
  const connected = state === 'connected'
  const active = connected ? connection?.path : undefined
  const pending = isConnectionDialing(verdict) ? connection?.pendingPath : null
  const direct =
    active && active !== 'relay' && !isRemoteConnectionPath(active)
      ? active
      : pending && pending !== 'relay' && !isRemoteConnectionPath(pending)
        ? pending
        : isTailscaleEndpoint(host.endpoint)
          ? 'tailscale'
          : 'lan'
  const paths: MobileConnectionPath[] = [direct]
  const remote = isRemoteConnectionPath(active)
    ? active
    : isRemoteConnectionPath(pending)
      ? pending
      : 'remote'
  if (host.remoteAccess || isRemoteConnectionPath(active) || isRemoteConnectionPath(pending)) {
    paths.push(remote)
  }
  if (host.relay || active === 'relay' || pending === 'relay') {
    paths.push('relay')
  }
  const lastConnected = data.hostLastConnected[host.id] ?? host.lastConnected
  const lastSeen = lastConnected > 0 ? formatEventTime(lastConnected, getUiIntlLocale()) : null
  const info = data.worktreeInfo[host.id]
  const workers = liveHostAgents(info, state)?.filter(({ agent }) => {
    if (agent.activity?.listed === false) {
      return false
    }
    const verdict = listedAgentVerdict(agent)
    return Boolean(verdict ? verdict.childOf : agent.parentPaneKey)
  })
  const bots = data.bots.rows.filter(
    (row): row is Extract<HomeBotRow, { kind: 'bot' }> =>
      row.kind === 'bot' && row.pairedHostId === host.id
  )
  const action = verdict.kind === 'auth-failed' ? props.onPair : props.onReconnect

  return (
    <View style={styles.page}>
      <MobileNativeChatBackdrop />
      <NavBar
        title={display.title}
        leading={
          <MotionPressable
            accessibilityRole="button"
            accessibilityLabel={t('common.back', 'Back')}
            onPress={props.onBack}
            style={styles.round}
          >
            <ChevronLeft size={20} color={colors.textPrimary} />
          </MotionPressable>
        }
        trailing={
          <MotionPressable
            accessibilityRole="button"
            accessibilityLabel={t('components.hostCard.hostActions', 'Actions for {{title}}', {
              title: display.title
            })}
            onPress={props.onMore}
            style={styles.round}
          >
            <Ellipsis size={20} color={colors.textPrimary} />
          </MotionPressable>
        }
      />
      <ScrollView
        contentContainerStyle={[
          styles.content,
          isWideLayout && { maxWidth: contentMaxWidth },
          { paddingBottom: insets.bottom + spacing.lg }
        ]}
      >
        <View style={styles.banner}>
          <MachineGlyph
            kind={display.machineKind}
            size={42}
            strokeWidth={1.55}
            color={colors.textPrimary}
          />
          <View style={styles.identity}>
            <Text style={styles.model}>
              {display.descriptorLine ?? display.machineLine ?? display.title}
            </Text>
            <View style={styles.status}>
              <StatusDot state={state} verdict={verdict} />
              <Text style={styles.meta}>{verdictDisplayLabel(verdict, t)}</Text>
            </View>
            {'detail' in verdict && verdict.detail ? (
              <Text style={styles.meta}>{verdict.detail}</Text>
            ) : null}
          </View>
        </View>
        <SectionHeader first title={t('home.computers.paths', 'Connection methods')} />
        <ListGroup separatorInset={LIST_WELL_INSET}>
          {paths.map((path) => {
            const current = path === active
            const unavailable = path === direct && skipsDirectEndpoint(host)
            const value = current
              ? t('home.computers.current', 'Current')
              : pending === path
                ? t('connection.connectionHealth.connecting', 'Connecting…')
                : unavailable
                  ? t('home.computers.unavailable', 'Unavailable')
                  : connected
                    ? t('home.computers.configured', 'Configured')
                    : t('connection.connectionHealth.disconnected', 'Disconnected')
            return (
              <ListRow
                key={path}
                leading={<IconWell icon={path === direct ? Wifi : Server} />}
                title={mobileConnectionPathLabel(path, t)}
                subtitle={
                  path === direct && !unavailable ? hostEndpointLabel(host.endpoint, t) : undefined
                }
                value={value}
                valueColor={current ? colors.statusGreen : undefined}
                valueIcon={current ? <Check size={16} color={colors.statusGreen} /> : undefined}
              />
            )
          })}
        </ListGroup>
        {bots.length > 0 ? (
          <>
            <SectionHeader title={t('home.tabs.bots', 'Bots')} />
            <ListGroup separatorInset={LIST_WELL_INSET}>
              {bots.map((row) => {
                const offline = !connected || row.offline
                const status = offline
                  ? t('home.computers.offline', 'Offline')
                  : row.needsYou > 0
                    ? t('home.computers.pending', '{{count}} pending', { count: row.needsYou })
                    : row.dot || row.bot.paused
                      ? botStatusLine(row.dot ?? 'inactive', Boolean(row.bot.paused), t)
                      : undefined
                return (
                  <ListRow
                    key={row.key}
                    title={row.title}
                    leading={
                      <MobileBotAvatar
                        circular
                        size={30}
                        avatar={mobileBotAvatarSource(row.bot, row.computerKey)}
                      />
                    }
                    value={status}
                    navigates={!offline}
                    onPress={offline ? undefined : () => props.onOpenBot(row)}
                  />
                )
              })}
            </ListGroup>
          </>
        ) : null}
        <SectionHeader title={t('home.computers.device', 'Device')} />
        <ListGroup separatorInset={LIST_WELL_INSET}>
          {workers ? (
            <ListRow
              leading={<IconWell icon={Activity} />}
              title={t('home.computers.workers', 'Workers')}
              value={String(workers.length)}
              expanded={workers.length > 0 ? workersExpanded : undefined}
              navigates={workers.length > 0 && !workersExpanded}
              onPress={workers.length > 0 ? () => setWorkersExpanded((open) => !open) : undefined}
            />
          ) : null}
          {workersExpanded
            ? workers?.map(({ agent, executionHost, worktreeId, workspaceName }) => {
                const verdict = listedAgentVerdict(agent)
                return (
                  <ListRow
                    key={`${executionHost?.id ?? ''}\n${worktreeId}\n${agent.paneKey}`}
                    title={verdict?.title.trim() || agentListTitle(agent)}
                    subtitle={[executionHost?.label, workspaceName].filter(Boolean).join(' · ')}
                    value={agentStateLabel(verdict?.status ?? agentDotState(agent, data.now), t)}
                    navigates
                    onPress={() =>
                      openSession({
                        hostId: host.id,
                        executionHost: executionHost?.id,
                        worktreeId,
                        name: workspaceName,
                        paneKey: agent.paneKey,
                        standalone: true
                      })
                    }
                  />
                )
              })
            : null}
          <ListRow
            leading={<IconWell icon={Folder} />}
            title={t('home.computers.workspaces', 'Workspaces')}
            value={
              connected && info?.agents && !info.catalogUnavailable
                ? String(info.totalWorktrees)
                : undefined
            }
            navigates
            onPress={() => data.router.push(`/h/${encodeURIComponent(host.id)}`)}
          />
          {lastSeen ? (
            <ListRow
              leading={<IconWell icon={CalendarClock} />}
              title={t('home.computers.lastConnected', 'Last connected')}
              value={lastSeen}
            />
          ) : null}
        </ListGroup>
        {action ? (
          <MotionPressable
            accessibilityRole="button"
            style={[styles.action, styles.reconnect]}
            onPress={action}
          >
            <Text style={styles.label}>
              {verdict.kind === 'auth-failed'
                ? t('home.computers.pairComputer', 'Pair a computer')
                : connected
                  ? t('hostScreen.hostListActionSheetActions.reconnect', 'Reconnect')
                  : t('hostScreen.hostListActionSheetActions.connect', 'Connect')}
            </Text>
          </MotionPressable>
        ) : null}
        <MotionPressable accessibilityRole="button" style={styles.action} onPress={props.onRemove}>
          <Text style={[styles.label, styles.danger]}>
            {t('home.screen.removeComputerTitle', 'Remove computer')}
          </Text>
        </MotionPressable>
      </ScrollView>
    </View>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  page: { flex: 1, backgroundColor: colors.groupedPage },
  round: {
    width: 44,
    height: 44,
    borderRadius: radii.pill,
    backgroundColor: colors.sheetGroup,
    alignItems: 'center',
    justifyContent: 'center'
  },
  content: { width: '100%', alignSelf: 'center', paddingHorizontal: layout.screenInset },
  banner: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.lg,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.xl
  },
  identity: { flex: 1, gap: spacing.xs },
  model: { ...type.detailTitle, color: colors.textPrimary },
  status: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  meta: { ...type.meta, color: colors.textSecondary, flexShrink: 1 },
  action: {
    minHeight: 48,
    alignItems: 'center',
    justifyContent: 'center',
    padding: spacing.md,
    marginTop: spacing.md
  },
  reconnect: {
    marginTop: spacing.lgx,
    borderRadius: radii.pill,
    backgroundColor: colors.iconWellFill
  },
  label: { ...type.button, color: colors.textPrimary, textAlign: 'center' },
  danger: { color: colors.statusRed }
}))
