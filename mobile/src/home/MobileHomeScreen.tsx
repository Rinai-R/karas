import { useFocusEffect } from 'expo-router'
import { StatusBar } from 'expo-status-bar'
import { Search } from 'lucide-react-native'
import { useCallback, useMemo, useRef, useState, type ReactNode } from 'react'
import { Alert, BackHandler, StyleSheet, View, type HostInstance } from 'react-native'
import Svg, { Defs, LinearGradient, RadialGradient, Rect, Stop } from 'react-native-svg'
import { GlassTarget } from '../../modules/orca-glass/src'
import { GestureHandlerRootView } from 'react-native-gesture-handler'
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useSoftKeyboard } from '../platform/keyboard/keyboard-occlusion'
import { useMobileDictationClearance } from '../dictation/mobile-dictation-host-context'
import { AgentSpinnerActiveContext } from '../agents/presentation/agent-spinner-visibility'
import { useOpenMobileAutomations } from '../automations/use-open-mobile-automations'
import { spacing } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColorScheme, useMobileColors } from '../theme/use-mobile-color-scheme'
import { handOffPastedPairingCode } from '../pairing/pasted-pairing-code'
import { useMobileHomeData } from './use-mobile-home-data'
import { useHomeSparePage } from './use-home-spare-page'
import { MobileAddComputerSheet } from './MobileAddComputerSheet'
import { HOME_TABS, type HomeTabId } from './tabs/home-tabs'
import { MobileHomeAutomationsTab } from './tabs/MobileHomeAutomationsTab'
import {
  MobileHomeBotsBottomBar,
  NEW_HOME_BOTS_SEARCH,
  type HomeBotsSearch
} from './tabs/MobileHomeBotsBottomBar'
import { MobileHomeBotsTab } from './tabs/MobileHomeBotsTab'
import { MobileHomeComputersTab } from './tabs/MobileHomeComputersTab'
import { MobileHomeSettingsTab } from './tabs/MobileHomeSettingsTab'
import { HomeNewBotSheet } from './bots/HomeNewBotSheet'
import { homeNewBotComputers, type HomeBotRow } from './bots/home-bot-rows'
import { botGroupRouteHref } from '../bots/bot-group-room-host'
import { useOpenBotHome } from '../bots/use-open-bot-home'
import { MobileHomeFab } from './tabs/MobileHomeFab'
import { MobileHomeTabBar, MobileHomeTabBarKey } from './tabs/MobileHomeTabBar'

// Floating button height (56), gap above the tab bar, hitSlop (6), and breathing room for trailing controls.
const FAB_CLEARANCE = 56 + spacing.lg + 6 + spacing.md

export function MobileHomeScreen() {
  const styles = useThemedStyles(stylesSheet)
  const colors = useMobileColors()
  const scheme = useMobileColorScheme()
  const t = useMobileTranslation()
  const data = useMobileHomeData()
  useHomeSparePage(data.hostCatalogLoaded ? data.sortedHosts.map((host) => host.id) : [])
  const insets = useSafeAreaInsets()
  const openMobileAutomations = useOpenMobileAutomations()
  const [tab, setTab] = useState<HomeTabId>('bots')
  // A tab mounts on first visit and then stays mounted, keeping its scroll and data.
  const [visitedTabs, setVisitedTabs] = useState<ReadonlySet<HomeTabId>>(() => new Set(['bots']))
  const [automationsHostId, setAutomationsHostId] = useState<string | null>(null)
  const [newBotOpen, setNewBotOpen] = useState(false)
  const [addComputerOpen, setAddComputerOpen] = useState(false)
  // Open while the search bar shows in place of the tab bar, on Bots only.
  const [botsSearch, setBotsSearch] = useState<HomeBotsSearch | null>(null)
  const openBotHome = useOpenBotHome({ standalone: true })
  const [tabBarHeight, setTabBarHeight] = useState(0)
  const [searchBarHeight, setSearchBarHeight] = useState(0)
  const [focused, setFocused] = useState(true)
  // The tabs' pages, which the floating bar's glass shows through.
  const pagesRef = useRef<HostInstance>(null)
  useFocusEffect(
    useCallback(() => {
      setFocused(true)
      return () => setFocused(false)
    }, [])
  )
  const searching = tab === 'bots' && botsSearch !== null
  // What Home's bottom chrome covers: the floating tab bar, or the search bar in its place.
  const bottomCovered = searching ? searchBarHeight : tabBarHeight
  // The pill floats over whatever screen is on top, so only a focused Home asks it to clear Home's bars.
  useMobileDictationClearance(focused ? bottomCovered : 0)

  const selectTab = useCallback((next: HomeTabId) => {
    setTab(next)
    setVisitedTabs((visited) => (visited.has(next) ? visited : new Set([...visited, next])))
  }, [])

  // Android Back closes the search, then returns to Bots, before it leaves the app.
  useFocusEffect(
    useCallback(() => {
      if (tab === 'bots' && botsSearch === null) {
        return undefined
      }
      const subscription = BackHandler.addEventListener('hardwareBackPress', () => {
        if (tab === 'bots') {
          setBotsSearch(null)
        } else {
          selectTab('bots')
        }
        return true
      })
      return () => subscription.remove()
    }, [botsSearch, selectTab, tab])
  )

  const { router } = data

  const openAutomations = useCallback(
    (hostId: string) => openMobileAutomations(hostId),
    [openMobileAutomations]
  )

  const pairDesktop = useCallback(() => router.push('/pair-scan'), [router])
  const openComputers = useCallback(() => selectTab('computers'), [selectTab])
  const openAddComputer = useCallback(() => setAddComputerOpen(true), [])
  const closeAddComputer = useCallback(() => setAddComputerOpen(false), [])
  const pastePairingCode = useCallback(
    (code: string) => {
      handOffPastedPairingCode(code)
      router.push('/pair-scan')
    },
    [router]
  )
  const openBot = useCallback(
    (row: HomeBotRow, paneKey?: string) =>
      // A shared agent opens while its owner's computer is away: its page says so.
      row.kind === 'shared'
        ? router.push(
            `/h/${encodeURIComponent(row.pairedHostId)}/shared/${encodeURIComponent(row.environmentId)}`
          )
        : row.offline
          ? Alert.alert(
              t('bots.list.cantReach', 'Can’t reach {{host}}. Its bots show when it’s back.', {
                host: row.hostLabel
              })
            )
          : row.kind === 'bot'
            ? openBotHome(row, row.bot, paneKey ? { paneKey } : undefined)
            : router.push(botGroupRouteHref(row.pairedHostId, row.group.id, row.executionHost)),
    [openBotHome, router, t]
  )
  const { bots, allClients } = data
  // + shows only when a connected computer takes a new bot; the tab's lines say why not.
  const canCreateBot = useMemo(
    () => homeNewBotComputers(bots, t).some((computer) => computer.refusal === undefined),
    [bots, t]
  )
  const openNewBot = useCallback(() => setNewBotOpen(true), [])
  const clientOf = useCallback(
    (pairedHostId: string) =>
      allClients.find((entry) => entry.hostId === pairedHostId)?.client ?? null,
    [allClients]
  )

  const automationsHostConnected =
    automationsHostId != null && data.hostStates[automationsHostId] === 'connected'
  const automationsHasFab = automationsHostId != null && automationsHostConnected
  // + shows only where it can work: Automations on a connected computer.
  const fab =
    tab === 'automations' && automationsHasFab
      ? {
          label: t('home.automationsTab.newAutomation', 'New automation'),
          onPress: () => openMobileAutomations(automationsHostId, { create: true })
        }
      : null
  // The tab bar floats over the page: every tab's list scrolls clear of it.
  const pageBottomInset = spacing.xl + tabBarHeight
  const automationsBottomInset = pageBottomInset + (automationsHasFab ? FAB_CLEARANCE : 0)

  return (
    // Rows and sheets drag; no gesture root sits above Home.
    <GestureHandlerRootView style={styles.container}>
      <StatusBar style={scheme === 'dark' ? 'light' : 'dark'} />
      <Svg pointerEvents="none" style={StyleSheet.absoluteFill} width="100%" height="100%">
        <Defs>
          <LinearGradient id="homeBg" x1="0" y1="0" x2="0" y2="1">
            <Stop offset="0" stopColor={colors.backdropTop} stopOpacity={1} />
            <Stop offset="1" stopColor={colors.backdropBottom} stopOpacity={1} />
          </LinearGradient>
          <RadialGradient id="homeGlow" cx="25%" cy="0%" rx="90%" ry="42%">
            <Stop
              offset="0"
              stopColor={colors.backdropGlow}
              stopOpacity={scheme === 'dark' ? 0.24 : 0.48}
            />
            <Stop offset="1" stopColor={colors.backdropTop} stopOpacity={0} />
          </RadialGradient>
        </Defs>
        <Rect x={0} y={0} width="100%" height="100%" fill="url(#homeBg)" />
        <Rect x={0} y={0} width="100%" height="100%" fill="url(#homeGlow)" />
      </Svg>
      <SafeAreaView style={styles.fill} edges={['top']}>
        <View style={styles.fill}>
          <GlassTarget ref={pagesRef} style={styles.fill}>
            {HOME_TABS.map((id) =>
              visitedTabs.has(id) ? (
                <HomeTabPane key={id} visible={id === tab} spinnerActive={focused && id === tab}>
                  {id === 'bots' ? (
                    <MobileHomeBotsTab
                      data={data}
                      bottomInset={searching ? spacing.xl + searchBarHeight : pageBottomInset}
                      active={id === tab}
                      search={botsSearch}
                      onSearchChange={setBotsSearch}
                      onNewBot={canCreateBot ? openNewBot : undefined}
                      onOpenBot={openBot}
                      onOpenComputers={openComputers}
                      onAddComputer={openAddComputer}
                    />
                  ) : id === 'computers' ? (
                    <MobileHomeComputersTab
                      data={data}
                      bottomInset={pageBottomInset}
                      onAddComputer={openAddComputer}
                    />
                  ) : id === 'settings' ? (
                    <MobileHomeSettingsTab bottomInset={pageBottomInset} />
                  ) : (
                    <MobileHomeAutomationsTab
                      active={id === tab}
                      hosts={data.sortedHosts}
                      connectedHosts={data.connectedHosts}
                      hostCatalog={data.hostCatalog}
                      hostCatalogLoaded={data.hostCatalogLoaded}
                      hostCatalogAuthoritative={data.hostCatalogAuthoritative}
                      hostStates={data.hostStates}
                      bottomInset={automationsBottomInset}
                      onOpenAutomations={openAutomations}
                      onHostChange={setAutomationsHostId}
                    />
                  )}
                </HomeTabPane>
              ) : null
            )}
          </GlassTarget>
          <MobileHomeFab
            visible={fab != null}
            accessibilityLabel={fab?.label ?? ''}
            bottom={spacing.lg + tabBarHeight}
            onPress={() => fab?.onPress()}
          />
          {!searching ? (
            <View
              pointerEvents="none"
              style={[styles.bottomFade, { height: 96 + Math.max(insets.bottom, spacing.md) }]}
            >
              <Svg style={StyleSheet.absoluteFill} width="100%" height="100%">
                <Defs>
                  <LinearGradient id="homeBottomFade" x1="0" y1="0" x2="0" y2="1">
                    <Stop offset="0" stopColor={colors.backdropBottom} stopOpacity={0} />
                    <Stop offset="0.55" stopColor={colors.backdropBottom} stopOpacity={0.78} />
                    <Stop offset="1" stopColor={colors.backdropBottom} stopOpacity={0.96} />
                  </LinearGradient>
                </Defs>
                <Rect x={0} y={0} width="100%" height="100%" fill="url(#homeBottomFade)" />
              </Svg>
            </View>
          ) : null}
          {searching ? (
            <View style={styles.searchBar}>
              <MobileHomeBotsBottomBar
                search={botsSearch}
                onSearchChange={setBotsSearch}
                onClose={() => setBotsSearch(null)}
                bottomInset={insets.bottom}
                onCoveredHeightChange={setSearchBarHeight}
              />
            </View>
          ) : (
            <View
              style={[styles.dock, { paddingBottom: Math.max(insets.bottom, spacing.md) }]}
              onLayout={(event) => setTabBarHeight(event.nativeEvent.layout.height)}
              pointerEvents="box-none"
            >
              <HomeTabBarUnderKeyboard focused={focused}>
                <View style={styles.dockRow}>
                  <MobileHomeTabBar
                    glassTarget={pagesRef}
                    tabs={HOME_TABS}
                    active={tab}
                    botsBadge={data.bots.needsYou}
                    onSelect={selectTab}
                  />
                  {tab === 'bots' && data.hostCatalog.length > 0 ? (
                    <MobileHomeTabBarKey
                      glassTarget={pagesRef}
                      icon={Search}
                      accessibilityLabel={t('home.bots.search', 'Search bots')}
                      onPress={() => setBotsSearch(NEW_HOME_BOTS_SEARCH)}
                    />
                  ) : null}
                </View>
              </HomeTabBarUnderKeyboard>
            </View>
          )}
        </View>
        <MobileAddComputerSheet
          visible={addComputerOpen}
          onClose={closeAddComputer}
          onScanCode={pairDesktop}
          onConnectDirect={pastePairingCode}
        />
        <HomeNewBotSheet
          visible={newBotOpen}
          bots={bots}
          clientOf={clientOf}
          onClose={() => setNewBotOpen(false)}
        />
      </SafeAreaView>
    </GestureHandlerRootView>
  )
}

function HomeTabPane(props: { visible: boolean; spinnerActive: boolean; children: ReactNode }) {
  const styles = useThemedStyles(stylesSheet)
  return (
    <View style={props.visible ? styles.fill : styles.hidden}>
      <AgentSpinnerActiveContext value={props.spinnerActive}>
        {props.children}
      </AgentSpinnerActiveContext>
    </View>
  )
}

// The keyboard covers the tab bar, so it steps out and a tab's bottom search bar sits right on the keyboard.
function HomeTabBarUnderKeyboard(props: { focused: boolean; children: ReactNode }) {
  const styles = useThemedStyles(stylesSheet)
  const keyboardUp = useSoftKeyboard().visible
  // Hidden, not unmounted, so its badges don't replay their entrance; a keyboard above Home leaves it be.
  return <View style={props.focused && keyboardUp && styles.hidden}>{props.children}</View>
}

const stylesSheet = themedStyleSheet((colors) => ({
  // Settings' grouped grey, so Home's white groups read in light.
  container: { flex: 1, backgroundColor: colors.groupedPage },
  fill: { flex: 1 },
  hidden: { display: 'none' },
  // The tab bar and its search key float over the page's last rows.
  dock: {
    position: 'absolute',
    left: spacing.md,
    right: spacing.md,
    bottom: 0
  },
  bottomFade: { position: 'absolute', left: 0, right: 0, bottom: 0 },
  dockRow: { flexDirection: 'row', gap: spacing.sm },
  searchBar: { position: 'absolute', left: 0, right: 0, bottom: 0 }
}))
