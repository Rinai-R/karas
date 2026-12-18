import { createElement, type ReactNode } from 'react'
import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { expect, it, onTestFinished, vi } from 'vitest'
import { NavBar } from '../components/nav-bar/NavBar'
import { MobileSessionRouteScreen } from './MobileSessionRouteScreen'
import type { MobileSessionTab } from './tabs/mobile-session-tabs'
import type { MobileSessionTabSummary } from './tabs/mobile-session-tab-rows'

let botHome: string | undefined
let visibleTabs: MobileSessionTab[]
vi.mock('expo-router', () => ({ useLocalSearchParams: () => ({ botHome }) }))
vi.mock('./use-mobile-session-controller', () => ({
  useMobileSessionController: () => ({
    terminalPreferencesReady: true,
    accessoryPreferencesReady: true,
    nativeChatController: { sessionViewReady: true, nativeChatPreWorkAgent: null },
    presentedConnState: 'connected',
    connState: 'connected',
    routeBot: { bot: { id: 'bot', name: 'Assistant', chatSessionId: 'home', avatar: null } },
    visibleTabs,
    activeSessionTab: visibleTabs[0],
    activeSessionTabId: visibleTabs[0].id,
    terminals: [],
    terminalResume: { subscribe: () => () => {}, anyCatchingUp: () => false }
  })
}))
vi.mock('./session-shell-request', () => ({ SessionShellRequestScope: 'Scope' }))
vi.mock('./use-session-route-request', () => ({ useSessionRouteRequest: () => null }))
vi.mock('../components/feedback/MobileStateView', () => ({ MobileStateView: 'Loading' }))
vi.mock('react-native', () => ({
  View: 'View',
  Text: 'Text',
  Pressable: 'Pressable',
  ScrollView: 'ScrollView',
  StyleSheet: { create: Object, absoluteFill: {} }
}))
vi.mock('react-native-safe-area-context', () => ({
  SafeAreaView: 'SafeAreaView',
  useSafeAreaInsets: () => ({ top: 0, bottom: 0 })
}))
vi.mock('react-native-gesture-handler', () => ({ GestureDetector: 'GestureDetector' }))
vi.mock('lucide-react-native', () => ({
  ChevronLeft: 'Back',
  MoreHorizontal: 'More',
  PanelLeftOpen: 'Open',
  Plus: 'Plus'
}))
vi.mock('../../modules/orca-glass/src', () => ({ GlassTarget: 'GlassTarget' }))
vi.mock('./mobile-session-styles', () => ({ stylesSheet: {} }))
vi.mock('../theme/themed-styles', () => ({
  themedStyleSheet: () => ({}),
  useThemedStyles: () => ({})
}))
vi.mock('../theme/use-mobile-color-scheme', () => ({ useMobileColors: () => ({}) }))
vi.mock('../theme/mobile-theme', () => ({ spacing: { md: 12, lg: 16, xl: 20 } }))
vi.mock('../hooks/use-now', () => ({ useNow: () => 0 }))
vi.mock('../layout/responsive-layout', () => ({
  useResponsiveLayout: () => ({ isWideLayout: false })
}))
vi.mock('./native-chat/MobileNativeChatBackdrop', () => ({ MobileNativeChatBackdrop: 'Backdrop' }))
vi.mock('./MobileSessionContentRow', () => ({ MobileSessionContentRow: 'Content' }))
vi.mock('./MobileSessionSheets', () => ({ MobileSessionSheets: 'Sheets' }))
vi.mock('./tabs/MobileWorkerAutoCloseStrip', () => ({ MobileWorkerAutoCloseStrip: 'Strip' }))
vi.mock('./tabs/use-mobile-session-sidebar', () => ({
  useMobileSessionSidebar: () => ({ open: true, docked: false })
}))
vi.mock('./tabs/MobileSessionSidebarStage', () => ({
  MobileSessionSidebarStage: ({ panel, children }: { panel: ReactNode; children: ReactNode }) =>
    createElement('Stage', null, panel, children)
}))
vi.mock('../components/motion/css-transition', () => ({ MotionView: 'MotionView' }))
vi.mock('../components/controls/press-feedback', () => ({ pressFeedbackStyle: () => ({}) }))
vi.mock('../components/feedback/StatusDot', () => ({ StatusDot: 'Status' }))
vi.mock('../platform/accessibility/use-reduced-motion', () => ({ useReduceMotion: () => true }))
vi.mock('../platform/haptics/haptics', () => ({ triggerSelection: vi.fn() }))
vi.mock('./tabs/MobileSessionOtherWorkspaces', () => ({ MobileSessionOtherWorkspaces: 'Other' }))
vi.mock('./tabs/MobileSessionSidebarPlaces', () => ({ MobileSessionSidebarPlaces: 'Places' }))
vi.mock('./tabs/MobileSessionSidebarFade', () => ({ SidebarFade: 'Fade' }))
vi.mock('./tabs/MobileSessionTabStopConfirm', () => ({
  useMobileSessionTabStopConfirm: () => ({}),
  useMobileSessionKeepRunningOnClose: () => () => false
}))
vi.mock('./tabs/MobileSessionSidebarTabs', () => ({
  MobileSessionSidebarTabs: ({ tabs }: { tabs: readonly MobileSessionTabSummary[] }) =>
    tabs.map(({ tab, title }) =>
      createElement('Row', { key: tab.id, accessibilityRole: 'tab' }, title)
    )
}))
vi.mock('../bots/MobileBotAvatar', () => ({ MobileBotAvatar: 'Avatar' }))
vi.mock('../components/icons/ItemsIcons', () => ({
  ItemsIcon: 'Items',
  ItemsNeedYouIcon: 'NeedYou'
}))
vi.mock('../components/glass/GlassSurface', () => ({ GlassSurface: 'Glass' }))
vi.mock('../components/nav-bar/NavBar', () => ({ NavBar: 'NavBar', NavBarRefreshLine: 'Refresh' }))
vi.mock('../components/nav-bar/NavBarButton', () => ({ NavBarButton: 'Button' }))
vi.mock('../query/refresh-hint', () => ({ useRefreshHint: () => false }))
vi.mock('./MobileSessionHeaderMoreMenu', () => ({ MobileSessionHeaderMoreMenu: 'Menu' }))
vi.mock('./MobileSessionTitleBlock', () => ({ MobileSessionTitleBlock: 'Title' }))
vi.mock('./tabs/MobileSessionTabMark', () => ({ MobileSessionTabMark: 'Mark' }))
vi.mock('./tabs/MobileSessionTabsButton', () => ({ MobileSessionTabsButton: 'Tabs' }))
vi.mock('./tabs/use-mobile-session-tab-swipe', () => ({ useMobileSessionTabSwipe: () => ({}) }))
vi.mock('../layout/host-sidebar-reveal', () => ({ useHostSidebarReveal: () => null }))
vi.mock('../layout/use-top-chrome-space', () => ({ useTopChromeSpace: () => ({}) }))
vi.mock('../platform/keyboard/keyboard-persisting-taps', () => ({
  useKeyboardPersistingTaps: () => null
}))

it.each([
  ['embedded', '1'],
  ['standalone', undefined]
])('keeps the %s sidebar in sync with open chats', (_, param) => {
  botHome = param
  visibleTabs = [
    {
      type: 'agent-session',
      id: 'a',
      sessionId: 'home',
      title: 'Chat',
      agent: 'codex',
      isActive: true
    },
    {
      type: 'agent-session',
      id: 'b',
      sessionId: 'side',
      title: 'Release notes',
      agent: 'codex',
      isActive: false
    }
  ]
  let renderer!: ReactTestRenderer
  act(() => {
    renderer = create(createElement(MobileSessionRouteScreen))
  })
  onTestFinished(() => {
    act(() => renderer.unmount())
  })
  const titles = () =>
    renderer.root.findAllByProps({ accessibilityRole: 'tab' }).map((row) => row.children[0])
  expect(titles()).toEqual(['Home', 'Release notes'])
  expect(renderer.root.findAllByType(NavBar)).toHaveLength(param === '1' ? 0 : 1)
  visibleTabs = [visibleTabs[0], { ...visibleTabs[1], title: 'Release checklist' }]
  act(() => renderer.update(createElement(MobileSessionRouteScreen)))
  expect(titles()).toEqual(['Home', 'Release checklist'])
})
