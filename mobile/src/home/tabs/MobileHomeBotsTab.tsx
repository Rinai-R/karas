import { Bot, Laptop, Plus, Users } from 'lucide-react-native'
import { useCallback, useMemo, useRef, useState } from 'react'
import {
  ActivityIndicator,
  Animated as ScrollAnimated,
  Pressable,
  RefreshControl,
  Text,
  View
} from 'react-native'
import type { HostInstance } from 'react-native'
import { MobileBotsListEnd } from '../../bots/MobileBotsSectionHeader'
import { pairedHostIdOfBotsKey } from '../../bots/host-bots-read'
import { ListGroup } from '../../components/list/ListGroup'
import { HostUpdateNotice } from '../../host-update-notice/HostUpdateNotice'
import { MobileNoMatchState } from '../../components/feedback/MobileStateView'
import { NavBarButton } from '../../components/nav-bar/NavBarButton'
import { PullDownMenu } from '../../components/nav-bar/PullDownMenu'
import type { ActionSheetAction } from '../../components/sheets/ActionSheetModal'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useResponsiveLayout } from '../../layout/responsive-layout'
import { layout, pressedStyle, spacing, type } from '../../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
import type { HomeBotRow, HomeBotsUnavailable } from '../bots/home-bot-rows'
import { homeBotRowsNamingComputer, MobileHomeBotRows } from '../bots/MobileHomeBotRow'
import { MobileHomeNeedsYouRows } from '../bots/MobileHomeNeedsYouRows'
import { homeListStylesSheet } from '../home-list-styles'
import { useHomeNewGroup } from '../bots/use-home-new-group'
import { MobileHomeAppMoveBanner } from '../MobileHomeAppMoveBanner'
import { MobileHomeAppUpdateCard } from '../MobileHomeAppUpdateCard'
import { MobileHomeSectionHeading } from '../MobileHomeSectionHeading'
import { SheetPrimaryButton } from '../../components/sheets/SheetPrimaryButton'
import {
  MobileSharedAgentRequestRows,
  useSharedAgentRequests
} from '../bots/MobileSharedAgentRequestRows'
import type { MobileHomeData } from '../use-mobile-home-data'
import {
  filterHomeBotRows,
  homeBotsFilterCount,
  type HomeBotsSearch
} from './MobileHomeBotsBottomBar'
import { MobileHomeTabEmpty } from './MobileHomeTabEmpty'
import { homeBotsNotice } from './home-bots-notice'
import { MobileHomeTabHeader, useMobileHomeTabTitle } from './MobileHomeTabHeader'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'

/** Home's first tab: what needs you, then every bot on every paired computer and the servers they relay. */
export function MobileHomeBotsTab(props: {
  data: MobileHomeData
  bottomInset: number
  /** The tab is showing; a hidden tab keeps its list. */
  active: boolean
  /** Open while the search bar shows in place of the tab bar; it narrows the Bots group. */
  search: HomeBotsSearch | null
  onSearchChange: (search: HomeBotsSearch) => void
  /** Absent when no connected computer takes a new bot. */
  onNewBot?: () => void
  onOpenBot: (row: HomeBotRow, paneKey?: string) => void
  /** Opens the Computers tab. */
  onOpenComputers: () => void
  /** Opens the unified Add computer sheet. */
  onAddComputer: () => void
}) {
  const colors = useMobileColors()
  const styles = useThemedStyles(stylesSheet)
  const list = useThemedStyles(homeListStylesSheet)
  const t = useMobileTranslation()
  const { isWideLayout, contentMaxWidth } = useResponsiveLayout()
  const { data, search, onSearchChange } = props
  const tabTitle = useMobileHomeTabTitle()
  const [menuOpen, setMenuOpen] = useState(false)
  const [refreshing, setRefreshing] = useState(false)
  const newRef = useRef<HostInstance>(null)
  const { allClients } = data
  const clientOf = useCallback(
    (hostId: string) => allClients.find((entry) => entry.hostId === hostId)?.client ?? null,
    [allClients]
  )
  const newGroup = useHomeNewGroup({
    hosts: data.sortedHosts,
    bots: data.bots,
    hostStates: data.hostStates,
    clientOf,
    router: data.router,
    active: props.active
  })
  const newActions: ActionSheetAction[] = [
    ...(props.onNewBot
      ? [
          {
            id: 'new-bot',
            label: t('bots.section.newBot', 'New bot'),
            icon: Bot,
            closeBeforePress: true,
            onPress: props.onNewBot
          }
        ]
      : []),
    ...(newGroup.available
      ? [
          {
            id: 'new-group',
            label: t('bots.groups.newGroup', 'New group'),
            icon: Users,
            closeBeforePress: true,
            onPress: newGroup.start
          }
        ]
      : [])
  ]
  const paired = data.hostCatalog.length > 0
  // Home has no manual order, so Reorder… stays on the computer's page. Settings shows in every state,
  // pairing and loading included.
  const header = (
    <MobileHomeTabHeader
      large
      title={t('home.title', 'Orca')}
      tabTitle={tabTitle}
      subtitle={
        paired ? (
          <Pressable
            accessibilityRole="button"
            accessibilityHint={t('home.computersHint', 'Shows your computers')}
            hitSlop={{ top: 8, bottom: 8 }}
            onPress={props.onOpenComputers}
            style={({ pressed }) => pressed && pressedStyle}
          >
            <Text style={styles.subtitle} numberOfLines={1}>
              {t('home.computersOnline', '{{count}} computers online', {
                count: data.connectedHosts.length,
                defaultValue_one: '{{count}} computer online'
              })}
            </Text>
          </Pressable>
        ) : undefined
      }
      trailing={
        newActions.length > 0 ? (
          <NavBarButton
            ref={newRef}
            icon={Plus}
            accessibilityLabel={
              newActions.length === 1 ? newActions[0].label : t('home.bots.new', 'New bot or group')
            }
            active={menuOpen}
            // With one choice, + opens it straight away instead of a one-row menu.
            onPress={newActions.length === 1 ? newActions[0].onPress : () => setMenuOpen(true)}
          />
        ) : undefined
      }
    />
  )
  const chrome = (
    <>
      <PullDownMenu
        visible={menuOpen}
        anchorRef={newRef}
        groups={[newActions]}
        onClose={() => setMenuOpen(false)}
      />
      {newGroup.sheets}
    </>
  )
  const hostIds = useMemo(() => data.hostCatalog.map((host) => host.id), [data.hostCatalog])
  const requests = useSharedAgentRequests(hostIds)
  const listed = requests.length > 0
  const notice = useMemo(() => homeBotsNotice(data.bots, t, listed), [data.bots, t, listed])
  const { rows } = data.bots
  const listedRows = useWhileActive(rows, props.active)
  const shown = useMemo(
    () => (search ? filterHomeBotRows(listedRows, search.query, search.filter) : listedRows),
    [listedRows, search]
  )
  const waiting = useMemo(
    () => (search ? [] : listedRows.filter((row) => row.kind === 'bot' && row.needsYou > 0)),
    [listedRows, search]
  )
  // Names follow every listed bot, not the matches, so typing never changes a row's line.
  const nameComputer = useMemo(() => homeBotRowsNamingComputer(listedRows), [listedRows])
  if (!data.hostCatalogLoaded) {
    return header
  }
  if (!paired) {
    const wide = isWideLayout && {
      maxWidth: contentMaxWidth,
      width: '100%' as const,
      alignSelf: 'center' as const
    }
    return (
      <>
        {header}
        <View style={[styles.emptyWrap, wide, { paddingBottom: props.bottomInset }]}>
          <MobileHomeAppMoveBanner />
          <MobileHomeTabEmpty
            centred
            icon={Laptop}
            title={t('home.emptyState.connectComputer', 'Connect your computer')}
            message={t(
              'home.computers.emptyBody',
              'Connect a computer over relay, LAN, or QR code to control your bots and sessions.'
            )}
          />
          <View style={styles.emptyAction}>
            <SheetPrimaryButton
              icon={Plus}
              label={t('home.addComputer.title', 'Add computer')}
              onPress={props.onAddComputer}
            />
          </View>
        </View>
      </>
    )
  }
  // Pull to refresh redials computers that are down and reads every connected one's agents again.
  const refresh = () => {
    setRefreshing(true)
    void data.refreshAgents().finally(() => setRefreshing(false))
  }
  const narrowed =
    search !== null && (search.query.trim() !== '' || homeBotsFilterCount(search.filter) > 0)
  const listStyle = [
    { paddingBottom: props.bottomInset },
    isWideLayout && {
      maxWidth: contentMaxWidth,
      width: '100%' as const,
      alignSelf: 'center' as const
    }
  ]
  return (
    <>
      {header}
      {notice.kind === 'empty' ? (
        <MobileHomeTabEmpty icon={Bot} title={notice.title} message={notice.message} />
      ) : notice.kind === 'update' && notice.entries.length === 1 && notice.entries[0] ? (
        <HostUpdateNotice
          variant="screen"
          feature={t('home.bots.needsNewerOrca', 'Bots need a newer version.')}
          {...homeBotsUpdateTarget(notice.entries[0])}
          bottomInset={props.bottomInset}
        />
      ) : notice.kind === 'update' ? (
        <ScrollAnimated.ScrollView {...tabTitle.scrollProps} contentContainerStyle={listStyle}>
          <View style={styles.content}>
            <HomeBotsUpdateRows entries={notice.entries} />
          </View>
        </ScrollAnimated.ScrollView>
      ) : (
        <ScrollAnimated.ScrollView
          {...tabTitle.scrollProps}
          contentContainerStyle={listStyle}
          keyboardShouldPersistTaps="handled"
          keyboardDismissMode="on-drag"
          refreshControl={
            <RefreshControl
              refreshing={refreshing}
              onRefresh={refresh}
              tintColor={colors.textSecondary}
              colors={[colors.textSecondary]}
            />
          }
        >
          <View style={styles.content}>
            <MobileHomeAppMoveBanner />
            <MobileSharedAgentRequestRows requests={requests} />
            {waiting.length > 0 ? (
              <>
                <MobileHomeSectionHeading
                  title={t('home.bots.needsYou', 'Needs you')}
                  count={waiting.length}
                  first
                />
                <View style={list.group}>
                  <MobileHomeNeedsYouRows rows={waiting} onOpen={props.onOpenBot} />
                </View>
              </>
            ) : null}
            {shown.length === 0 && narrowed ? (
              <MobileNoMatchState
                onClear={() => onSearchChange({ ...search, query: '' })}
                clearLabel={
                  homeBotsFilterCount(search.filter) > 0
                    ? t('home.bots.clearSearchAndFilters', 'Clear search and filters')
                    : undefined
                }
              />
            ) : shown.length > 0 ? (
              <>
                <MobileHomeSectionHeading
                  title={t('bots.section.title', 'Bots')}
                  count={shown.length}
                  first={waiting.length === 0}
                />
                <View style={list.group}>
                  <MobileHomeBotRows
                    rows={shown}
                    grouped
                    nameComputer={nameComputer}
                    onOpen={props.onOpenBot}
                  />
                </View>
              </>
            ) : null}
            {narrowed ? null : notice.kind === 'waiting' ? (
              <View style={styles.connecting}>
                <ActivityIndicator size="small" color={colors.textSecondary} />
              </View>
            ) : (
              <>
                {notice.lines.length > 0 ? (
                  <MobileBotsListEnd lines={notice.lines} underRows={rows.length > 0} />
                ) : null}
                {notice.updates.length > 0 ? <HomeBotsUpdateRows entries={notice.updates} /> : null}
              </>
            )}
            <MobileHomeAppUpdateCard />
          </View>
        </ScrollAnimated.ScrollView>
      )}
      {chrome}
    </>
  )
}

/** `value` while `active`; hidden, the last shown one, so a hidden tab's search and grouping stay idle. */
function useWhileActive<T>(value: T, active: boolean): T {
  const [kept, setKept] = useState(value)
  if (active && kept !== value) {
    setKept(value)
  }
  return active ? value : kept
}

/** The paired computer, with its Update; a server is named and its computer updates it. */
function homeBotsUpdateTarget(entry: HomeBotsUnavailable) {
  const hostId = pairedHostIdOfBotsKey(entry.key)
  return entry.desktopLabel === undefined && hostId
    ? { hostId, hostName: entry.label }
    : { serverName: entry.label }
}

function HomeBotsUpdateRows(props: { entries: readonly HomeBotsUnavailable[] }) {
  const t = useMobileTranslation()
  return (
    <ListGroup>
      {props.entries.map((entry) => (
        <HostUpdateNotice
          key={entry.key}
          variant="row"
          feature={t('home.bots.needsNewerOrca', 'Bots need a newer version.')}
          {...homeBotsUpdateTarget(entry)}
        />
      ))}
    </ListGroup>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  // Inset groups on the grey page, set apart by space alone.
  content: { paddingHorizontal: layout.screenInset },
  subtitle: { ...type.footnote, color: colors.textSecondary },
  connecting: { alignItems: 'center', paddingVertical: spacing.xl, marginTop: 32 },
  emptyWrap: { flex: 1, paddingHorizontal: spacing.lg },
  emptyAction: { paddingBottom: spacing.md }
}))
