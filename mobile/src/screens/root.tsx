import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { BackHandler, RefreshControl, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native'
import Animated, {
  LinearTransition,
  useAnimatedStyle,
  useReducedMotion,
  useSharedValue,
  type SharedValue
} from 'react-native-reanimated'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import type { Computer } from '../desk/computer'
import { useComputers } from '../desk/desks'
import { asksOf, byState, homeOf, loose, titleOf, waits, workersOf, type On } from '../desk/look'
import type { Bot, Home, Session, Topic } from '../desk/types'
import { tr } from '../i18n'
import { go, type PageProps } from '../nav'
import { setSettings, toggled, useSettings } from '../settings'
import { useStyles, useTheme, type Theme } from '../theme'
import { Waits } from '../ui/avatar'
import { Backdrop, Button, Fade, GlassButton, Press } from '../ui/basics'
import { Icon } from '../ui/icon'
import { FoldingGroup } from '../ui/list'
import { Appear } from '../ui/motion'
import { BotLine, SessionLine, TopicLine } from '../ui/rows'
import { openSheet } from '../ui/sheet'
import { glide, TabBar } from '../ui/tab-bar'
import { newsOf, useUpdate } from '../updates'
import { Computers } from './computer'
import { nameOf, NewSheet, reachText, ScopeSheet } from './sheets'
import { Settings } from './settings'

type Found = {
  bots: (On<Bot> & { home: Home })[]
  sessions: On<Session>[]
  topics: (On<Topic> & { home: Home })[]
}

/** What the home page lists: what waits for the user first, then what is at work. */
function gather(computers: Computer[], query: string): Found {
  const wanted = (text: string): boolean => text.toLowerCase().includes(query)
  const found: Found = { bots: [], sessions: [], topics: [] }
  for (const computer of computers) {
    const { home } = computer
    if (!home) {
      continue
    }
    const all = query ? home.sessions.filter((s) => !home.bots.some((b) => b.home === s.id)) : loose(home)
    found.bots.push(...home.bots.filter((bot) => wanted(bot.name)).map((it) => ({ computer, home, it })))
    found.sessions.push(...all.filter((s) => wanted(titleOf(s))).map((it) => ({ computer, it })))
    if (query) {
      found.topics.push(...home.topics.filter((t) => wanted(t.title)).map((it) => ({ computer, home, it })))
    }
  }
  const rank = ({ home, it }: Found['bots'][number]): number => {
    if (asksOf(home, it).length) {
      return 0
    }
    const own = [homeOf(home, it), ...workersOf(home, it)]
    return own.some((session) => session?.state === 'working') ? 1 : 2
  }
  // Bots keep their places otherwise, as on the computer.
  found.bots.sort((a, b) => rank(a) - rank(b))
  found.sessions.sort((a, b) => byState(a.it, b.it))
  return found
}

function HomeTab({ computers, query, only }: { computers: Computer[]; query?: string; only?: string }) {
  const s = useStyles(make)
  const theme = useTheme()
  const insets = useSafeAreaInsets()
  const { folded, opened } = useSettings()
  // Rows move when their order changes. While one unfolds they must keep up with it instead.
  const [settled, setSettled] = useState(opened)
  const move = settled === opened ? MOVE : undefined
  useEffect(() => {
    const timer = setTimeout(() => setSettled(opened), 400)
    return () => clearTimeout(timer)
  }, [opened])
  const [pulling, setPulling] = useState(false)
  const words = (query ?? '').trim().toLowerCase()
  // A search looks on every computer.
  const shown = words || !only ? computers : computers.filter((c) => c.id === only)
  const { bots, sessions, topics } = gather(shown, words)
  const toggle = (id: string) => () => setSettings({ folded: toggled(folded, id) })
  const refresh = (): void => {
    setPulling(true)
    shown.forEach((computer) => computer.reach !== 'online' && computer.reconnect())
    setTimeout(() => setPulling(false), 700)
  }

  if (!computers.length) {
    return (
      <View style={s.welcome}>
        <View style={s.welcomeIcon}>
          <Icon name="MonitorSmartphone" size={34} color={theme.wellInk} />
        </View>
        <Text style={s.welcomeTitle}>{tr('Pair your computer', '配对你的电脑')}</Text>
        <Text style={s.welcomeText}>
          {tr(
            'In Karas on your computer, open Settings > Remote control and scan the code it shows.',
            '在电脑上的 Karas 里打开「设置 > 远程控制」，扫描配对码。'
          )}
        </Text>
        <Button label={tr('Scan the code', '扫描二维码')} onPress={() => go('Pair', undefined)} style={s.welcomeButton} />
      </View>
    )
  }
  const waiting = shown.filter((computer) => !computer.home)
  return (
    <ScrollView
      contentContainerStyle={[s.list, { paddingBottom: insets.bottom + 112 }]}
      keyboardShouldPersistTaps="handled"
      showsVerticalScrollIndicator={false}
      refreshControl={
        <RefreshControl
          refreshing={pulling}
          onRefresh={refresh}
          tintColor={theme.textMuted}
          colors={[theme.actionText]}
          progressBackgroundColor={theme.bgRaised}
        />
      }
    >
      {bots.length > 0 && (
        <FoldingGroup
          title={tr('Bots', '机器人')}
          count={bots.length}
          open={!!words || !folded.includes('bots')}
          waiting={bots.some(({ home, it }) => asksOf(home, it).length > 0)}
          onToggle={toggle('bots')}
        >
          {bots.map(({ computer, home, it }) => (
            <Animated.View key={`${computer.id}/${it.id}`} layout={move}>
              <BotLine computer={computer} home={home} bot={it} plain={!!words} />
            </Animated.View>
          ))}
        </FoldingGroup>
      )}
      {sessions.length + topics.length > 0 && (
        <FoldingGroup
          title={tr('Sessions', '会话')}
          count={sessions.length + topics.length}
          open={!!words || !folded.includes('sessions')}
          waiting={sessions.some(({ it }) => it.state === 'asks')}
          onToggle={toggle('sessions')}
        >
          {sessions.map(({ computer, it }) => (
            <Animated.View key={`${computer.id}/${it.id}`} layout={move}>
              <SessionLine computer={computer} session={it} where={computers.length > 1} />
            </Animated.View>
          ))}
          {topics.map(({ computer, home, it }) => (
            <TopicLine key={`${computer.id}/${it.id}`} computer={computer} home={home} topic={it} />
          ))}
        </FoldingGroup>
      )}
      {bots.length + sessions.length + topics.length === 0 && (
        <Text style={s.note}>
          {words
            ? tr('No bot, session or topic is called that.', '没有匹配的机器人、会话或话题')
            : waiting.length
              ? waiting.map((c) => `${nameOf(c)}: ${reachText(c)}`).join('\n')
              : tr('Nothing here yet. Start something with the plus above.', '这里还没有机器人和会话，点右上角加号开始。')}
        </Text>
      )}
    </ScrollView>
  )
}

const MOVE = LinearTransition.duration(260)

type Sliding = { at: SharedValue<number>; over: SharedValue<boolean>; width: number; tab: number }

/** One of the three tabs, or its title. It lies where it is from the one that is shown. */
function Tab({ at, over, index, width, tab, children }: Sliding & { index: number; children: ReactNode }) {
  // The page only follows a part of the way, and fades, so that a tap over two tabs isn't a rush.
  const style = useAnimatedStyle(() => {
    const away = (index - at.value) / (over.value ? 2 : 1)
    return {
      opacity: over.value && index === 1 ? 0 : Math.max(0, 1 - Math.abs(away) * 1.6),
      transform: [{ translateX: away * width * 0.22 }]
    }
  })
  return (
    <Animated.View
      style={[StyleSheet.absoluteFill, style]}
      pointerEvents={tab === index ? 'auto' : 'none'}
      accessibilityElementsHidden={tab !== index}
      importantForAccessibility={tab === index ? 'auto' : 'no-hide-descendants'}
    >
      {children}
    </Animated.View>
  )
}

export function RootPage({ navigation }: PageProps<'Root'>) {
  const s = useStyles(make)
  const theme = useTheme()
  const insets = useSafeAreaInsets()
  const still = useReducedMotion()
  const computers = useComputers()
  const news = newsOf(useUpdate())
  const [tab, setTab] = useState(0)
  const [only, setOnly] = useState<string>()
  const [query, setQuery] = useState<string>()
  const [width, setWidth] = useState(400)
  const at = useSharedValue(0)
  const over = useSharedValue(false)
  const sliding: Sliding = { at, over, width, tab }
  const scoped = computers.find((computer) => computer.id === only)

  const pick = useCallback((to: number) => {
    setTab(to)
    setQuery(undefined)
  }, [])
  useEffect(() => {
    const back = BackHandler.addEventListener('hardwareBackPress', () => {
      if (!navigation.isFocused() || (query === undefined && tab === 0)) {
        return false
      }
      if (query !== undefined) {
        setQuery(undefined)
      } else {
        glide(at, over, 0, still)
        setTab(0)
      }
      return true
    })
    return () => back.remove()
  }, [navigation, query, tab, at, over, still])

  const titles = [
    scoped ? nameOf(scoped) : tr('All computers', '所有电脑'),
    tr('Computers', '电脑'),
    tr('Settings', '设置')
  ]
  const offline = scoped
    ? scoped.reach === 'offline' || scoped.reach === 'over'
    : computers.length > 0 && computers.every((c) => c.reach === 'offline' || c.reach === 'over')
  // What waits on a computer that isn't shown still marks the title.
  const hidden = !!scoped && computers.some((computer) => computer !== scoped && waits(computer))
  return (
    <View style={s.page} onLayout={(event) => setWidth(event.nativeEvent.layout.width)}>
      <Backdrop />
      <View style={[s.header, { paddingTop: insets.top + 12 }]}>
        <View style={s.bars}>
          <Tab {...sliding} index={0}>
            <View style={s.bar}>
              <Press
                style={s.scope}
                onPress={
                  computers.length < 2
                    ? undefined
                    : () =>
                        openSheet(tr('Which computer', '看哪台电脑'), <ScopeSheet only={only} onPick={setOnly} />)
                }
              >
                <Text style={s.name} numberOfLines={1}>
                  {computers.length === 1 ? nameOf(computers[0]!) : titles[0]}
                </Text>
                {offline && <Text style={s.offline}>{tr('offline', '离线')}</Text>}
                {computers.length > 1 && <Icon name="ChevronDown" size={18} color={theme.textMuted} />}
                {hidden && <Waits />}
              </Press>
              {computers.length > 0 && (
                <>
                  <GlassButton
                    icon="Search"
                    label={tr('Search', '搜索')}
                    onPress={() => setQuery(query === undefined ? '' : undefined)}
                  />
                  <GlassButton
                    icon="Plus"
                    label={tr('New', '新建')}
                    onPress={() => openSheet(tr('New', '新建'), <NewSheet only={only} />)}
                  />
                </>
              )}
            </View>
          </Tab>
          <Tab {...sliding} index={1}>
            <View style={s.bar}>
              <Text style={[s.name, s.scope]}>{titles[1]}</Text>
              <GlassButton icon="Plus" label={tr('Add a computer', '添加电脑')} onPress={() => go('Pair', undefined)} />
            </View>
          </Tab>
          <Tab {...sliding} index={2}>
            <View style={s.bar}>
              <Text style={[s.name, s.scope]}>{titles[2]}</Text>
            </View>
          </Tab>
        </View>
        {query !== undefined && (
          <Appear style={s.search}>
            <Icon name="Search" size={18} color={theme.textMuted} />
            <TextInput
              style={s.input}
              value={query}
              onChangeText={setQuery}
              autoFocus
              placeholder={tr('Search bots, sessions and topics', '搜索机器人、会话和话题')}
              placeholderTextColor={theme.textMuted}
              returnKeyType="search"
            />
            <Press style={s.clear} onPress={() => setQuery(undefined)} accessibilityLabel={tr('End search', '关闭搜索')}>
              <Icon name="X" size={18} color={theme.textMuted} />
            </Press>
          </Appear>
        )}
      </View>
      <View style={s.tabs}>
        <Tab {...sliding} index={0}>
          <HomeTab computers={computers} query={query} only={only} />
        </Tab>
        <Tab {...sliding} index={1}>
          <Computers />
        </Tab>
        <Tab {...sliding} index={2}>
          <Settings />
        </Tab>
      </View>
      <Fade height={116 + insets.bottom} color={theme.backdropBottom} />
      <TabBar
        at={at}
        over={over}
        tab={tab}
        onPick={pick}
        labels={[tr('Home', '首页'), titles[1]!, titles[2]!]}
        news={[undefined, undefined, news]}
      />
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    page: { flex: 1, overflow: 'hidden' },
    header: { paddingHorizontal: 20, paddingBottom: 6 },
    bars: { height: 44 },
    bar: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 44 },
    scope: { flex: 1, minWidth: 0, flexDirection: 'row', alignItems: 'center', gap: 6, minHeight: 44 },
    name: {
      flexShrink: 1,
      fontSize: 22,
      lineHeight: 28,
      fontWeight: '600',
      letterSpacing: -0.3,
      color: t.textPrimary,
      textAlignVertical: 'center'
    },
    offline: { fontSize: 14, color: t.textSecondary },
    search: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 8,
      marginTop: 8,
      paddingLeft: 14,
      height: 46,
      borderRadius: 23,
      backgroundColor: t.glassVeil,
      borderWidth: 1,
      borderColor: t.glassRim
    },
    input: { flex: 1, minWidth: 0, fontSize: 16, color: t.textPrimary, paddingVertical: 0 },
    clear: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
    tabs: { flex: 1 },
    // A heading that folds is taller, so this puts the first one where it is on the other tabs.
    list: { paddingHorizontal: 16, paddingTop: 8 },
    note: { margin: 20, fontSize: 14, lineHeight: 22, color: t.textSecondary },
    welcome: { flex: 1, alignItems: 'center', justifyContent: 'center', padding: 36, paddingBottom: 150 },
    welcomeIcon: {
      width: 76,
      height: 76,
      borderRadius: 24,
      alignItems: 'center',
      justifyContent: 'center',
      backgroundColor: t.iconWellFill
    },
    welcomeTitle: { marginTop: 20, fontSize: 20, lineHeight: 26, fontWeight: '600', color: t.textPrimary },
    welcomeText: { marginTop: 8, fontSize: 15, lineHeight: 22, textAlign: 'center', color: t.textSecondary },
    welcomeButton: { marginTop: 24, minWidth: 200 }
  })
