import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { Alert, StyleSheet } from 'react-native'
import { expect, it, onTestFinished, vi } from 'vitest'
import { MobileHomeScreen } from './MobileHomeScreen'
import { BotConversation } from './bots/BotConversation'
import { MobileHomeTabBar } from './tabs/MobileHomeTabBar'
import { MobileHomeComputersTab } from './tabs/MobileHomeComputersTab'

let connected = true
let height = 0
let os = 'android'
vi.mock('../platform/host-os', () => ({ hostOs: () => os }))
const open = vi.fn()
const openPane = vi.fn()
vi.mock('expo-router', () => ({ useLocalSearchParams: () => ({}), useFocusEffect: vi.fn() }))
vi.mock('expo-status-bar', () => ({ StatusBar: 'StatusBar' }))
vi.mock('react-native', () => ({
  View: 'View',
  StyleSheet: { flatten: (styles: object[]) => Object.assign({}, ...styles) },
  Alert: { alert: vi.fn() },
  Keyboard: { dismiss: vi.fn() }
}))
vi.mock('react-native-svg', () => ({
  default: 'Svg',
  Defs: 'Defs',
  LinearGradient: 'Gradient',
  Rect: 'Rect',
  Stop: 'Stop'
}))
vi.mock('@react-native-async-storage/async-storage', () => ({
  default: { getItem: async () => 'remembered' }
}))
vi.mock('react-native-gesture-handler', () => ({ GestureHandlerRootView: 'Root' }))
vi.mock('react-native-safe-area-context', () => ({
  SafeAreaView: 'Safe',
  useSafeAreaInsets: () => ({ bottom: 30 })
}))
vi.mock('../../modules/karas-glass/src', () => ({ GlassTarget: 'Target' }))
vi.mock('../theme/themed-styles', () => ({
  themedStyleSheet: (fn: (colors: object) => unknown) => fn({}),
  useThemedStyles: Object
}))
vi.mock('../theme/use-mobile-color-scheme', () => ({
  useMobileColorScheme: () => 'light',
  useMobileColors: () => ({})
}))
vi.mock('../theme/mobile-theme', () => ({ spacing: { sm: 8, md: 12, xl: 24 } }))
vi.mock('../i18n/use-mobile-translation', () => ({
  useMobileTranslation: () => (_: string, fallback: string, options: { host: string }) =>
    fallback.replace('{{host}}', options.host)
}))
vi.mock('../platform/keyboard/keyboard-occlusion', () => ({
  useSoftKeyboard: () => ({ visible: height > 0, height })
}))
vi.mock('../dictation/mobile-dictation-host-context', () => ({
  useMobileDictationClearance: vi.fn()
}))
vi.mock('../components/bottom-drawer/BottomDrawer', () => ({
  useOptionPager: () => ({ open }),
  OptionPager: ({ main }: { main: React.ReactNode }) => main
}))
vi.mock('../session/native-chat/MobileNativeChatBackdrop', () => ({
  MobileNativeChatBackdrop: 'Backdrop'
}))
vi.mock('../bots/bot-group-room-host', () => ({ botGroupRouteHref: vi.fn() }))
vi.mock('../bots/use-open-bot-home', () => ({ useOpenBotHome: () => openPane }))
vi.mock('./use-home-spare-page', () => ({ useHomeSparePage: vi.fn() }))
vi.mock('./HomeBackdrop', () => ({ HomeBackdrop: 'Background' }))
vi.mock('./MobileAddComputerSheet', () => ({ MobileAddComputerSheet: 'Add' }))
vi.mock('./bots/HomeNewBotSheet', () => ({ HomeNewBotSheet: 'NewBot' }))
vi.mock('./bots/BotWorkspace', () => ({ BotWorkspace: 'Workspace' }))
vi.mock('./bots/BotConversation', () => ({ BotConversation: 'Conversation' }))
vi.mock('./bots/home-bot-rows', () => ({ homeNewBotComputers: () => [] }))
vi.mock('./tabs/HomeTabPane', () => ({ HomeTabPane: 'Pane' }))
vi.mock('./tabs/MobileHomeAutomationsTab', () => ({ MobileHomeAutomationsTab: 'Automations' }))
vi.mock('./tabs/MobileHomeBotsTab', () => ({ MobileHomeBotsTab: 'Bots' }))
vi.mock('./tabs/MobileHomeBotsBottomBar', () => ({
  MobileHomeBotsBottomBar: 'Search',
  NEW_HOME_BOTS_SEARCH: {}
}))
vi.mock('./tabs/MobileHomeSettingsTab', () => ({ MobileHomeSettingsTab: 'Settings' }))
vi.mock('./tabs/MobileHomeComputersTab', () => ({ MobileHomeComputersTab: 'Computers' }))
vi.mock('./tabs/MobileHomeTabBar', () => ({
  BAR_HEIGHT: 56,
  MobileHomeTabBar: 'Tabs',
  dockStyles: {}
}))
vi.mock('react-native-reanimated', () => ({ Easing: { bezier: vi.fn() } }))
vi.mock('./use-mobile-home-data', () => ({
  useMobileHomeData: () => ({
    hostStates: { mac: connected ? 'connected' : 'reconnecting' },
    allClients: [],
    bots: {
      rows: [
        {
          kind: 'bot',
          key: 'remembered',
          pairedHostId: 'mac',
          hostLabel: 'Mac',
          bot: { chatSessionId: 'draft' }
        }
      ]
    }
  })
}))

async function mount() {
  let tree!: ReactTestRenderer
  connected = true
  height = 0
  os = 'android'
  await act(async () => {
    tree = create(<MobileHomeScreen />)
  })
  onTestFinished(() => {
    act(() => tree.unmount())
  })
  const tabs = () => tree.root.findByType(MobileHomeTabBar)
  return {
    chat: () => tree.root.findByType(BotConversation),
    computers: () => tree.root.findByType(MobileHomeComputersTab),
    refresh: () => act(() => tree.update(<MobileHomeScreen />)),
    dock() {
      return StyleSheet.flatten(tabs().parent?.parent?.props.style)
    },
    select(tab: string) {
      act(() => tabs().props.onSelect(tab))
      expect(tabs().props.active).toBe(tab)
    }
  }
}

it('keeps the same chat and reachable tabs when a v8 page retains the keyboard through an outage', async () => {
  const screen = await mount()
  const chat = screen.chat()
  expect(screen.dock().display).not.toBe('none')
  expect(chat.props.bottomInset).toBe(94)
  height = 330
  screen.refresh()
  expect(screen.dock().display).toBe('none')
  connected = false
  screen.refresh()
  for (const tab of ['computers', 'settings', 'bots']) {
    expect(screen.dock().display).not.toBe('none')
    expect(screen.dock().bottom).toBe(360)
    screen.select(tab)
  }
  expect(screen.chat()).toBe(chat)
  expect(screen.chat().props.bottomInset).toBe(94)
  height = 0
  screen.refresh()
  expect(screen.dock().bottom).toBe(30)
  height = 270
  screen.refresh()
  expect(screen.dock().bottom).toBe(300)
  connected = true
  screen.refresh()
  expect(screen.dock().display).toBe('none')
  expect(screen.chat().props.bottomInset).toBe(0)
})

it('counts the iOS home indicator only once when the offline keyboard is open', async () => {
  const screen = await mount()
  os = 'ios'
  connected = false
  height = 330
  screen.refresh()
  expect(screen.dock().bottom).toBe(330)
  height = 0
  screen.refresh()
  expect(screen.dock().bottom).toBe(30)
})

it('reports an unavailable workspace during reconnect and opens it once connected', async () => {
  const screen = await mount()
  connected = false
  screen.refresh()
  act(() => screen.chat().props.onWorkspace())
  expect(Alert.alert).toHaveBeenCalledWith('Cannot reach Mac')
  act(() => screen.chat().props.onOpenPane('bot-items'))
  expect(Alert.alert).toHaveBeenCalledTimes(2)
  expect(openPane).not.toHaveBeenCalled()
  expect(open).not.toHaveBeenCalled()
  connected = true
  screen.refresh()
  act(() => screen.chat().props.onWorkspace())
  expect(open).toHaveBeenCalledWith('workspace')
  act(() => screen.chat().props.onOpenPane('bot-items'))
  expect(openPane).toHaveBeenCalledWith(expect.anything(), expect.anything(), {
    paneKey: 'bot-items'
  })
})

it('keeps keyboard space for directory search after leaving the offline conversation', async () => {
  const screen = await mount()
  connected = false
  height = 330
  screen.refresh()
  act(() => screen.chat().props.onDirectory())
  expect(screen.dock().display).toBe('none')
})

it('keeps a disconnected detail reachable while respecting the connected detail layout', async () => {
  const screen = await mount()
  act(() => screen.chat().props.onDirectory())
  screen.select('computers')
  act(() => screen.computers().props.onDetailChange('mac'))
  expect(screen.dock().display).toBe('none')
  connected = false
  height = 240
  screen.refresh()
  expect(screen.dock().display).not.toBe('none')
  expect(screen.dock().bottom).toBe(270)
})
