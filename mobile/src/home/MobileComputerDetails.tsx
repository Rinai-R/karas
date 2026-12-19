import {
  Activity,
  CalendarClock,
  Check,
  ChevronLeft,
  ChevronRight,
  Ellipsis,
  Folder,
  Server,
  Wifi
} from 'lucide-react-native'
import { useState } from 'react'
import { ScrollView, StyleSheet, Text, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { isTailscaleEndpoint } from '../../../src/shared/remote-runtime/remote-runtime-tailscale-hint'
import { botStatusLine, mobileBotAvatarSource } from '../bots/host-bot-row-facts'
import { MobileBotAvatar } from '../bots/MobileBotAvatar'
import { listedAgentVerdict, liveHostAgents } from '../agents/agent-list-rows'
import { agentListTitle } from '../agents/agent-list-row-text'
import { MotionPressable } from '../components/MotionPressable'
import { StatusDot } from '../components/feedback/StatusDot'
import { IconWell, LIST_WELL_INSET } from '../components/icons/IconWell'
import { DisclosureChevron } from '../components/list/DisclosureChevron'
import { ListGroup, ListRow, SectionHeader } from '../components/list/ListGroup'
import { Presence } from '../components/motion/AutoHeight'
import { NavBar } from '../components/nav-bar/NavBar'
import type { HostCatalogEntry } from '../host-catalog/host-profile'
import { useHostDisplay } from '../host-descriptors/use-host-display'
import { formatEventTime } from '../i18n/event-time-format'
import { intlLocaleFor } from '../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../i18n/use-mobile-translation'
import { useResponsiveLayout } from '../layout/responsive-layout'
import { useOpenMobileSession } from '../session/use-open-mobile-session'
import { radii, spacing, type } from '../theme/mobile-theme'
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
import { HomeBackdrop } from './HomeBackdrop'
import { MachineGlyph } from './MobileHomeDesktopRow'
import type { MobileHomeData } from './use-mobile-home-data'

export function MobileComputerDetails(props: {
  host: HostCatalogEntry
  data: MobileHomeData
  bottomInset: number
  onBack: () => void
  onOpenBot: (row: HomeBotRow) => void
  onMore: () => void
  onReconnect?: () => void
  onPair: () => void
  onRemove: () => void
}) {
  const { host, data } = props
  const t = useMobileTranslation()
  const locale = intlLocaleFor(useMobileUiLocale())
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
  const lastSeen = lastConnected > 0 ? formatEventTime(lastConnected, locale) : null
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
      {/* The pager starts below the status bar. Match the window-sized canvas behind it. */}
      <View pointerEvents="none" style={[StyleSheet.absoluteFill, { top: -insets.top }]}>
        <HomeBackdrop chatVisible={false} />
      </View>
      <NavBar
        actionFrameSize={44}
        actionCount={1}
        actionInset={18}
        title={display.title}
        leading={
          <MotionPressable
            accessibilityRole="button"
            accessibilityLabel={t('common.back', 'Back')}
            onPress={props.onBack}
            hitSlop={2}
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
            hitSlop={2}
            style={styles.round}
          >
            <Ellipsis size={20} color={colors.textPrimary} />
          </MotionPressable>
        }
      />
      <ScrollView
        showsVerticalScrollIndicator={false}
        contentContainerStyle={[
          styles.content,
          isWideLayout && { maxWidth: contentMaxWidth },
          { paddingBottom: props.bottomInset + spacing.lg }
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
                compactText
                emphasis="content"
                wrapTitle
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
            <SectionHeader title={t('bots.section.title', 'Bots')} />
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
                    compactText
                    emphasis="content"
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
            <View>
              <ListRow
                compactText
                emphasis="content"
                leading={<IconWell icon={Activity} />}
                title={t('home.computers.workers', 'Workers')}
                value={String(workers.length)}
                expanded={workers.length > 0 ? workersExpanded : undefined}
                accessory={
                  workers.length > 0 ? (
                    <DisclosureChevron expanded={workersExpanded} collapsedDeg={0} expandedDeg={90}>
                      <ChevronRight size={15} color={colors.textMuted} />
                    </DisclosureChevron>
                  ) : undefined
                }
                onPress={workers.length > 0 ? () => setWorkersExpanded((open) => !open) : undefined}
              />
              <Presence>
                {workersExpanded && workers.length > 0
                  ? workers.map(({ agent, executionHost, worktreeId, workspaceName }) => {
                      const verdict = listedAgentVerdict(agent)
                      return (
                        <View
                          key={`${executionHost?.id ?? ''}\n${worktreeId}\n${agent.paneKey}`}
                          style={styles.worker}
                        >
                          <ListRow
                            compactText
                            title={verdict?.title.trim() || agentListTitle(agent)}
                            subtitle={[executionHost?.label, workspaceName]
                              .filter(Boolean)
                              .join(' · ')}
                            value={agentStateLabel(
                              verdict?.status ?? agentDotState(agent, data.now),
                              t
                            )}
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
                        </View>
                      )
                    })
                  : null}
              </Presence>
            </View>
          ) : null}
          <ListRow
            compactText
            emphasis="content"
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
              compactText
              emphasis="content"
              wrapTitle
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
        <MotionPressable
          accessibilityRole="button"
          style={[styles.action, styles.remove]}
          onPress={props.onRemove}
        >
          <Text style={[styles.label, styles.danger]}>
            {t('home.screen.removeComputerTitle', 'Remove computer')}
          </Text>
        </MotionPressable>
      </ScrollView>
    </View>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  page: { flex: 1, backgroundColor: colors.backdropBottom },
  round: {
    width: 44,
    height: 44,
    borderRadius: radii.pill,
    backgroundColor: colors.glassVeil,
    borderWidth: 1,
    borderColor: colors.cardTopRim,
    boxShadow: '0px 4px 12px rgba(15, 28, 56, 0.06)',
    alignItems: 'center',
    justifyContent: 'center'
  },
  content: { width: '100%', alignSelf: 'center', paddingHorizontal: spacing.lgx },
  worker: {
    marginLeft: LIST_WELL_INSET - spacing.lg,
    borderTopWidth: StyleSheet.hairlineWidth,
    borderTopColor: colors.separator
  },
  banner: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.lg,
    paddingHorizontal: spacing.sm,
    paddingTop: spacing.xl,
    paddingBottom: spacing.lg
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
    borderRadius: radii.pill
  },
  reconnect: { marginTop: spacing.lgx, backgroundColor: colors.iconWellFill },
  remove: { alignSelf: 'center', marginTop: spacing.md, paddingHorizontal: spacing.lgx },
  label: { ...type.button, color: colors.textPrimary, textAlign: 'center' },
  danger: { color: colors.statusRed }
}))
