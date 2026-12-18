import { useFocusEffect, useLocalSearchParams } from 'expo-router'
import { StatusBar } from 'expo-status-bar'
import { Search } from 'lucide-react-native'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import AsyncStorage from '@react-native-async-storage/async-storage'
import { Alert, BackHandler, StyleSheet, View, type HostInstance } from 'react-native'
import Svg, { Defs, LinearGradient, Rect, Stop } from 'react-native-svg'
import { HomeBackdrop } from './HomeBackdrop'
import { GlassTarget } from '../../modules/orca-glass/src'
import { GestureHandlerRootView } from 'react-native-gesture-handler'
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context'
import { useMobileTranslation } from '../i18n/use-mobile-translation'

import { useMobileDictationClearance } from '../dictation/mobile-dictation-host-context'
import { HomeTabBarUnderKeyboard, HomeTabPane } from './tabs/HomeTabPane'
import { OptionPager, useOptionPager } from '../components/bottom-drawer/BottomDrawer'
import { BotConversation, type ConversationBot } from './bots/BotConversation'
import { BotWorkspace } from './bots/BotWorkspace'
import { MobileNativeChatBackdrop } from '../session/native-chat/MobileNativeChatBackdrop'
import { RouteShownContext } from '../navigation/route-shown'

import { spacing } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColorScheme, useMobileColors } from '../theme/use-mobile-color-scheme'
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
import { MobileHomeTabBar, MobileHomeTabBarKey } from './tabs/MobileHomeTabBar'

const BOT_KEY = 'home.lastOpenedBot'

export function MobileHomeScreen() {
  const styles = useThemedStyles(stylesSheet)
  const colors = useMobileColors()
  const scheme = useMobileColorScheme()
  const t = useMobileTranslation()
  const data = useMobileHomeData()
  useHomeSparePage(data.hostCatalogLoaded ? data.sortedHosts.map((host) => host.id) : [])
  const insets = useSafeAreaInsets()
  const pager = useOptionPager<'workspace'>()
  const [detailHostId, setDetailHostId] = useState<string | null>(null)
  const [lastBotKey, setLastBotKey] = useState<string | null>()
  const pairedComputer = useLocalSearchParams<{ pairedComputer?: string }>().pairedComputer
  const [tab, setTab] = useState<HomeTabId>('bots')
  // A tab mounts on first visit and then stays mounted, keeping its scroll and data.
  const [visitedTabs, setVisitedTabs] = useState<ReadonlySet<HomeTabId>>(() => new Set(['bots']))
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
  const chatBackdrop = useRef<HostInstance>(null)
  useFocusEffect(
    useCallback(() => {
      setFocused(true)
      return () => setFocused(false)
    }, [])
  )
  const searching = tab === 'bots' && botsSearch !== null
  const showDetail = tab === 'computers' && detailHostId !== null
  // What Home's bottom chrome covers: the floating tab bar, or the search bar in its place.
  const bottomCovered = searching ? searchBarHeight : tabBarHeight
  // The pill floats over whatever screen is on top, so only a focused Home asks it to clear Home's bars.
  useMobileDictationClearance(focused ? bottomCovered : 0)

  const selectTab = useCallback((next: HomeTabId) => {
    setTab(next)
    setVisitedTabs((visited) => (visited.has(next) ? visited : new Set([...visited, next])))
  }, [])

  const { close: closeWorkspace, page } = pager
  useFocusEffect(
    useCallback(() => {
      if (tab === 'bots' && !botsSearch && !page) {
        return
      }
      const subscription = BackHandler.addEventListener('hardwareBackPress', () => {
        if (page) {
          closeWorkspace()
        } else if (showDetail) {
          setDetailHostId(null)
        } else if (tab === 'bots') {
          setBotsSearch(null)
        } else {
          selectTab('bots')
        }
        return true
      })
      return () => subscription.remove()
    }, [botsSearch, selectTab, tab, showDetail, page, closeWorkspace])
  )

  const { router } = data
  useEffect(() => {
    if (
      !pairedComputer ||
      !data.hostCatalogLoaded ||
      !data.hostCatalog.some((host) => host.id === pairedComputer)
    ) {
      return
    }
    router.setParams({ pairedComputer: undefined })
    setDetailHostId(pairedComputer)
    selectTab('computers')
  }, [pairedComputer, data.hostCatalogLoaded, data.hostCatalog, router, selectTab])
  const pairDesktop = useCallback(() => router.push('/pair-scan'), [router])
  const openComputers = useCallback(() => selectTab('computers'), [selectTab])
  const openAddComputer = useCallback(() => setAddComputerOpen(true), [])
  const closeAddComputer = useCallback(() => setAddComputerOpen(false), [])
  useEffect(() => {
    void AsyncStorage.getItem(BOT_KEY)
      .catch(() => null)
      .then((key) => setLastBotKey((current) => (current === undefined ? key : current)))
  }, [])
  const selectBot = useCallback(
    (row: ConversationBot) => {
      setLastBotKey(row.key)
      setBotsSearch(null)
      setDetailHostId(null)
      selectTab('bots')
      void AsyncStorage.setItem(BOT_KEY, row.key).catch(() => undefined)
    },
    [selectTab]
  )
  const openBot = useCallback(
    (row: HomeBotRow, paneKey?: string) => {
      if (row.kind === 'bot' && !row.offline && !paneKey) {
        return selectBot(row)
      }
      return (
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
              : router.push(botGroupRouteHref(row.pairedHostId, row.group.id, row.executionHost))
      )
    },
    [openBotHome, router, t, selectBot]
  )
  const { bots, allClients } = data
  const remembered = bots.rows.find(
    (row): row is ConversationBot => row.kind === 'bot' && row.key === lastBotKey
  )
  // Pin the first live choice. Resorting by unread count must never redirect the composer.
  const fallback =
    !remembered && lastBotKey !== undefined && (!lastBotKey || !bots.awaiting)
      ? bots.rows.find(
          (row): row is ConversationBot => row.kind === 'bot' && !!row.dot && !row.offline
        )
      : undefined
  const lastBot = remembered ?? fallback
  useEffect(() => {
    if (fallback) {
      setLastBotKey(fallback.key)
    }
  }, [fallback])
  const conversation = lastBot && !lastBot.offline && lastBot.dot ? lastBot : null
  const showChat = !!conversation && !botsSearch
  const chatVisible = tab === 'bots' && showChat
  const openDirectory = () => setBotsSearch(NEW_HOME_BOTS_SEARCH)
  useEffect(() => {
    if (page && !conversation) {
      closeWorkspace()
    }
  }, [page, conversation, closeWorkspace])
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

  const pageBottomInset = spacing.xl + tabBarHeight

  return (
    // Rows and sheets drag; no gesture root sits above Home.
    <GestureHandlerRootView style={styles.container}>
      <StatusBar style={scheme === 'dark' ? 'light' : 'dark'} />
      <GlassTarget ref={chatBackdrop} pointerEvents="none" style={StyleSheet.absoluteFill}>
        <HomeBackdrop chatVisible={chatVisible} />
      </GlassTarget>
      <SafeAreaView style={styles.fill} edges={['top']}>
        <OptionPager
          fill
          pager={pager}
          page={
            page && conversation ? (
              <View style={styles.fill}>
                <MobileNativeChatBackdrop />
                <BotWorkspace
                  data={data}
                  row={conversation}
                  onBack={closeWorkspace}
                  onOpenBot={openBot}
                />
              </View>
            ) : null
          }
          main={
            <View style={styles.fill}>
              {/* Android WebViews must draw once, outside the RenderNode replayed by the dock. */}
              {conversation && showChat && (
                <HomeTabPane visible={tab === 'bots'} spinnerActive={focused && tab === 'bots'}>
                  <RouteShownContext value={focused && tab === 'bots' && !page}>
                    <BotConversation
                      key={conversation.computerKey + conversation.key}
                      bot={conversation}
                      target={chatBackdrop}
                      rows={bots.rows}
                      client={clientOf(conversation.pairedHostId)}
                      bottomInset={tabBarHeight + spacing.sm}
                      onSelect={selectBot}
                      onDirectory={openDirectory}
                      onWorkspace={() => pager.open('workspace')}
                      onComputer={() => {
                        setDetailHostId(conversation.pairedHostId)
                        openComputers()
                      }}
                      onOpenPane={(paneKey) => openBot(conversation, paneKey)}
                    />
                  </RouteShownContext>
                </HomeTabPane>
              )}
              <GlassTarget
                ref={pagesRef}
                style={tab === 'bots' && showChat ? styles.hidden : styles.fill}
              >
                {HOME_TABS.map((id) =>
                  visitedTabs.has(id) && !(id === 'bots' && showChat) ? (
                    <HomeTabPane
                      key={id}
                      visible={id === tab}
                      spinnerActive={focused && id === tab}
                    >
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
                          detailHostId={detailHostId}
                          onDetailChange={setDetailHostId}
                          onOpenBot={openBot}
                          bottomInset={showDetail ? insets.bottom : pageBottomInset}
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
                          bottomInset={pageBottomInset}
                        />
                      )}
                    </HomeTabPane>
                  ) : null
                )}
              </GlassTarget>
              {!searching && !showDetail && !(tab === 'bots' && showChat) ? (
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
                  style={[
                    styles.dock,
                    { paddingBottom: Math.max(insets.bottom, spacing.md) },
                    showDetail && styles.hidden
                  ]}
                  onLayout={(event) => setTabBarHeight(event.nativeEvent.layout.height)}
                  pointerEvents="box-none"
                >
                  <HomeTabBarUnderKeyboard focused={focused}>
                    <View style={styles.dockRow}>
                      <MobileHomeTabBar
                        glassTarget={chatVisible ? chatBackdrop : pagesRef}
                        tabs={HOME_TABS}
                        active={tab}
                        botsBadge={data.bots.needsYou}
                        botIcon={lastBot?.kind === 'bot' ? lastBot.bot.tabIcon : undefined}
                        onSelect={selectTab}
                      />
                      {tab === 'bots' && !showChat && data.hostCatalog.length > 0 ? (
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
          }
        />
        <MobileAddComputerSheet
          visible={addComputerOpen}
          onClose={closeAddComputer}
          onScanCode={pairDesktop}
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
  dockRow: {
    flexDirection: 'row',
    gap: spacing.sm,
    alignSelf: 'center',
    width: '88%',
    maxWidth: 420
  },
  searchBar: { position: 'absolute', left: 0, right: 0, bottom: 0 }
}))
