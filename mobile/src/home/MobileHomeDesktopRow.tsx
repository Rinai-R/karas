import { ChevronRight, Laptop, Monitor, Server, type LucideIcon } from 'lucide-react-native'
import { Text, View } from 'react-native'
import { MotionPressable } from '../components/MotionPressable'
import { formatEventTime } from '../i18n/event-time-format'
import { intlLocaleFor } from '../i18n/ui-intl-locale'
import type { Translate } from '../i18n/mobile-i18n'
import { useMobileTranslation, useMobileUiLocale } from '../i18n/use-mobile-translation'
import { statusDotColor } from '../components/feedback/StatusDot'
import type { ConnectionVerdict } from '../transport/connection/connection-health'
import { verdictDisplayLabel } from '../transport/connection/connection-health'
import {
  mobileConnectionPathAccessibilityLabel,
  mobileConnectionPathLabel
} from '../transport/connection/mobile-connection-path-label'
import { useHostDisplay } from '../host-descriptors/use-host-display'
import type { MobileConnectionPath } from '../transport/connection/stable-logical-rpc-client'
import type { ConnectionState } from '../transport/connection/connection-state'
import type { HostCatalogEntry } from '../host-catalog/host-profile'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import {
  homeHostWorktreeSummary,
  type HostWorktreeInfo
} from '../worktree/catalog/home-worktree-info'
import { radii, spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'

const MACHINE_GLYPHS: Record<'laptop' | 'desktop' | 'server', LucideIcon> = {
  laptop: Laptop,
  desktop: Monitor,
  server: Server
}

/** The computer's own glyph (laptop, desktop or server); a desktop when it hasn't said. */
export function MachineGlyph({
  kind,
  ...icon
}: {
  kind: keyof typeof MACHINE_GLYPHS | null
  size: number
  color: string
  strokeWidth?: number
}) {
  const Glyph = kind ? MACHINE_GLYPHS[kind] : Monitor
  return <Glyph {...icon} />
}

const PROBLEM_VERDICTS: ReadonlySet<ConnectionVerdict['kind']> = new Set([
  'warning',
  'unreachable',
  'auth-failed'
])

function worktreeSummaries(info: HostWorktreeInfo | undefined, t: Translate) {
  const visual = homeHostWorktreeSummary(info, t)
  const accessibility =
    info && info.activeCount > 0 && (!info.catalogUnavailable || info.staleCounts)
      ? t(
          'components.hostCard.worktreeAccessibilitySummary',
          '{{summary}}, {{activeCount}} active',
          {
            summary: homeHostWorktreeSummary({ ...info, activeCount: 0 }, t),
            activeCount: info.activeCount
          }
        )
      : visual
  return { visual, accessibility }
}

export function MobileHomeDesktopRow(props: {
  host: HostCatalogEntry
  state: ConnectionState
  verdict: ConnectionVerdict
  path?: MobileConnectionPath
  lastConnected: number
  // The row owns fresh/stale/unavailable wording so callers cannot hide retained counts again (STA-3123).
  worktreeInfo?: HostWorktreeInfo
  /** Agents on this computer waiting on the user. */
  needsYou: number
  onPress: () => void
  onLongPress: () => void
}) {
  const styles = useThemedStyles(stylesSheet)
  const colors = useMobileColors()
  const t = useMobileTranslation()
  const locale = intlLocaleFor(useMobileUiLocale())
  const credentialUnavailable = props.host.credentialStatus === 'temporarily-unavailable'
  const credentialMissing = props.host.credentialStatus === 'missing'
  // No Relay is no evidence of an old desktop: current desktops make LAN-only pairings that never gain it.
  // Its why lives in the long-press sheet; the row says it in three words.
  // A Tailscale address keeps its "check Tailscale" hint: it may reach from anywhere.
  const sameNetworkOnly =
    props.verdict.kind === 'unreachable' &&
    !props.verdict.hint &&
    !props.host.relay &&
    !credentialMissing &&
    !credentialUnavailable
  const connected = props.state === 'connected' && !credentialUnavailable && !credentialMissing
  const statusLabel = credentialMissing
    ? t('components.hostCard.pairingInvalid', 'Pairing invalid')
    : credentialUnavailable
      ? t('components.hostCard.pairingTemporarilyUnavailable', 'Pairing temporarily unavailable')
      : sameNetworkOnly
        ? t('components.hostCard.offlineSameWifiOnly', 'Offline · same Wi-Fi only')
        : verdictDisplayLabel(props.verdict, t)
  const statusVerdict: ConnectionVerdict = credentialMissing
    ? { kind: 'auth-failed', label: statusLabel }
    : credentialUnavailable
      ? { kind: 'warning', label: statusLabel }
      : props.verdict
  const dotColor = statusDotColor(colors, props.state, statusVerdict)
  // The words take the dot's severity, so an amber warning never reads red.
  const statusColor = PROBLEM_VERDICTS.has(statusVerdict.kind) ? dotColor : colors.textSecondary
  const worktreeSummary = worktreeSummaries(props.worktreeInfo, t)
  const display = useHostDisplay(props.host)
  const credentialHint = credentialMissing
    ? t('components.hostCard.tapToPairAgain', 'Tap to pair again')
    : credentialUnavailable
      ? t('components.hostCard.unlockHint', 'Unlock your phone, then tap to retry')
      : null
  // The verdict's own second line (what to check on the desktop); credential copy wins.
  const verdictDetail =
    credentialHint === null && 'detail' in props.verdict ? (props.verdict.detail ?? null) : null
  // A relayed server whose rows can't be sent in one reply: its agents aren't listed, so say why.
  const tooLarge = (connected ? (props.worktreeInfo?.tooLargeHosts ?? []) : []).map((server) => ({
    key: server.hostId,
    text: t('components.hostCard.serverTooLarge', '{{name}}: too many workspaces to list', {
      name: server.label
    })
  }))
  // Keyed by what each line is about, so two servers sharing a label never collide.
  const details = [
    ...[credentialHint, verdictDetail].flatMap((text) => (text ? [{ key: text, text }] : [])),
    ...tooLarge
  ]
  const lastSeen =
    !connected && props.lastConnected > 0 ? formatEventTime(props.lastConnected, locale) : ''
  const showLastSeen = lastSeen && statusVerdict.kind === 'normal' && !statusVerdict.dialing
  const statusLine =
    connected && props.path
      ? mobileConnectionPathLabel(props.path, t)
      : showLastSeen
        ? t('home.computers.lastSeenAt', 'Last online · {{time}}', { time: lastSeen })
        : statusLabel
  const info = props.worktreeInfo
  const activity =
    connected && info && !info.catalogUnavailable && info.agents
      ? info.activeCount > 0
        ? t('home.hostCard.activeCount', '{{count}} active', { count: info.activeCount })
        : t('bots.row.idle', 'Idle')
      : null
  const retained = connected && !activity ? worktreeSummary.visual : null
  const needsYou = connected ? props.needsYou : 0
  const needsYouLabel =
    needsYou > 0
      ? needsYou === 1
        ? t('components.hostCard.needsYou_one', '{{count}} needs you', { count: needsYou })
        : t('components.hostCard.needsYou_other', '{{count}} need you', { count: needsYou })
      : null
  const accessibilityLabel = [
    t('components.hostCard.openHost', 'Open {{title}}', { title: display.title }),
    display.machineLine ?? display.descriptorLine,
    statusLabel,
    connected && props.path ? mobileConnectionPathAccessibilityLabel(props.path, t) : null,
    showLastSeen ? statusLine : null,
    connected ? worktreeSummary.accessibility : null,
    needsYouLabel,
    ...details.map((line) => line.text)
  ]
    .filter(Boolean)
    .join(', ')
  const optionsLabel = t('components.hostCard.hostActions', 'Actions for {{title}}', {
    title: display.title
  })

  return (
    <MotionPressable
      accessibilityRole="button"
      accessibilityLabel={accessibilityLabel}
      accessibilityActions={[{ name: 'longpress', label: optionsLabel }]}
      onAccessibilityAction={(event) => {
        if (event.nativeEvent.actionName === 'longpress') {
          props.onLongPress()
        }
      }}
      style={styles.row}
      onPress={props.onPress}
      onLongPress={props.onLongPress}
      delayLongPress={400}
    >
      <View style={styles.status}>
        <MachineGlyph
          kind={display.machineKind}
          size={25}
          color={colors.textPrimary}
          strokeWidth={1.7}
        />
        <View style={[styles.statusDot, { backgroundColor: dotColor }]} />
      </View>
      <View style={styles.text}>
        <Text style={styles.title} numberOfLines={1}>
          {display.title}
        </Text>
        <Text style={[styles.subtitle, { color: statusColor }]}>{statusLine}</Text>
        {retained ? <Text style={styles.detail}>{retained}</Text> : null}
        {details.map((line) => (
          <Text key={line.key} style={styles.detail} numberOfLines={3}>
            {line.text}
          </Text>
        ))}
      </View>
      <View style={styles.trailing}>
        {needsYouLabel || activity || showLastSeen ? (
          <Text style={styles.value}>
            {needsYouLabel ?? activity ?? t('home.computers.offline', 'Offline')}
          </Text>
        ) : null}
        <ChevronRight size={15} color={colors.textSecondary} />
      </View>
    </MotionPressable>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  row: {
    flexDirection: 'row',
    alignItems: 'center',
    minHeight: 76,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.md,
    gap: spacing.md
  },
  status: { width: 30, height: 30, justifyContent: 'center', alignItems: 'center' },
  statusDot: {
    position: 'absolute',
    bottom: -1,
    right: -3,
    width: 11,
    height: 11,
    borderWidth: 2,
    borderColor: colors.sheetGroup,
    borderRadius: radii.pill
  },
  text: { flex: 1, minWidth: 0, gap: spacing.xs },
  title: { ...type.rowTitle, fontWeight: '700', color: colors.textPrimary, letterSpacing: -0.2 },
  subtitle: { ...type.meta },
  detail: { ...type.meta, color: colors.textSecondary },
  trailing: { flexDirection: 'row', alignItems: 'center', gap: spacing.xs, maxWidth: '40%' },
  value: { ...type.meta, color: colors.textSecondary, flexShrink: 1, textAlign: 'right' }
}))
