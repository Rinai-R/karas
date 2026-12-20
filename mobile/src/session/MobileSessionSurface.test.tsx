import { createElement, type ReactNode } from 'react'
import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { expect, it, onTestFinished, vi } from 'vitest'
import { NavBar } from '../components/nav-bar/NavBar'
import { GlassSurface } from '../components/glass/GlassSurface'
import { NavBarButton } from '../components/nav-bar/NavBarButton'
import { MobileSessionTabsButton } from './tabs/MobileSessionTabsButton'
import { MobileSessionRouteScreen } from './MobileSessionRouteScreen'
import { MobileSessionConnectionBanner } from './MobileSessionConnectionBanner'
import { useMobileSessionController } from './use-mobile-session-controller'
import type { MobileSessionTab } from './tabs/mobile-session-tabs'
import type { MobileSessionTabSummary } from './tabs/mobile-session-tab-rows'

let botHome: string | undefined
const blurComposer = vi.fn()
let online = true
const openItems = vi.fn()
const toggleTabs = vi.fn()
const revealSidebar = vi.fn()
const leave = vi.fn()
let visibleTabs: MobileSessionTab[]
vi.mock('expo-router', () => ({ useLocalSearchParams: () => ({ botHome }) }))
vi.mock('./use-mobile-session-controller', () => ({
  useMobileSessionController: () => ({
    terminalPreferencesReady: true,
    accessoryPreferencesReady: true,
    nativeChatController: { sessionViewReady: true, nativeChatPreWorkAgent: null },
    presentedConnState: online ? 'connected' : 'reconnecting',
    connState: online ? 'connected' : 'reconnecting',
    statusDot: { state: online ? 'connected' : 'reconnecting' },
    routeBot: {
      needsYou: 1,
      bot: { id: 'bot', name: 'Assistant', chatSessionId: 'home', avatar: null }
    },
    itemsOnPhone: true,
    openBotPanel: openItems,
    requestLeaveSession: leave,
    visibleTabs,
    activeSessionTab: visibleTabs[0],
    activeSessionTabId: visibleTabs[0]?.id,
    terminals: [],
    terminalResume: { subscribe: () => () => {}, anyCatchingUp: () => false }
  })
}))
vi.mock('./session-shell-request', () => ({ SessionShellRequestScope: 'Scope' }))
vi.mock('./use-session-route-request', () => ({ useSessionRouteRequest: () => null }))
vi.mock('../components/feedback/MobileStateView', () => ({ MobileStateView: 'Loading' }))
vi.mock('react-native', () => ({
  Keyboard: { dismiss: () => blurComposer() },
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
vi.mock('../../modules/karas-glass/src', () => ({ GlassTarget: 'GlassTarget' }))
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
  useMobileSessionSidebar: () => ({ open: true, docked: false, toggle: toggleTabs })
}))
vi.mock('./tabs/MobileSessionSidebarStage', () => ({
  MobileSessionSidebarStage: ({ panel, children }: { panel: ReactNode; children: ReactNode }) =>
    createElement('Stage', null, panel, children)
}))
vi.mock('../components/motion/css-transition', () => ({ MotionView: 'MotionView' }))
vi.mock('../components/motion/AutoHeight', () => ({ Presence: 'Presence' }))
vi.mock('../components/MotionPressable', () => ({ MotionPressable: 'Pressable' }))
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
vi.mock('../components/nav-bar/NavBar', () => ({
  NavBar: ({ leading, center, trailing }: React.ComponentProps<typeof NavBar>) =>
    createElement('Bar', null, leading, center, trailing),
  NavBarRefreshLine: 'Refresh'
}))
vi.mock('../components/nav-bar/NavBarButton', () => ({ NavBarButton: 'Button' }))
vi.mock('../query/refresh-hint', () => ({ useRefreshHint: () => false }))
vi.mock('./MobileSessionHeaderMoreMenu', () => ({ MobileSessionHeaderMoreMenu: 'Menu' }))
vi.mock('./MobileSessionTitleBlock', () => ({ MobileSessionTitleBlock: 'Title' }))

it('releases the hosted composer when the conversation loses its connection', () => {
  let screen!: ReactTestRenderer
  onTestFinished(() => {
    online = true
    act(() => screen.unmount())
  })
  visibleTabs = []
  blurComposer.mockClear()
  act(() => {
    screen = create(createElement(MobileSessionRouteScreen))
  })
  expect(blurComposer).not.toHaveBeenCalled()
  online = false
  act(() => screen.update(createElement(MobileSessionRouteScreen)))
  expect(blurComposer).toHaveBeenCalledOnce()
})
vi.mock('./tabs/MobileSessionTabMark', () => ({ MobileSessionTabMark: 'Mark' }))
vi.mock('./tabs/MobileSessionTabsButton', () => ({ MobileSessionTabsButton: 'Tabs' }))
vi.mock('./tabs/use-mobile-session-tab-swipe', () => ({
  useMobileSessionTabSwipe: () => ({ tapIsDragEnd: () => false })
}))
vi.mock('../layout/host-sidebar-reveal', () => ({ useHostSidebarReveal: () => revealSidebar }))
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

it('gives Items, tabs, sidebar and back their own independently operable glass buttons', () => {
  botHome = undefined
  visibleTabs = [
    {
      type: 'agent-session',
      id: 'a',
      sessionId: 'home',
      title: 'Chat',
      agent: 'codex',
      isActive: true
    }
  ]
  let renderer!: ReactTestRenderer
  act(() => {
    renderer = create(createElement(MobileSessionRouteScreen))
  })
  onTestFinished(() => {
    act(() => renderer.unmount())
  })
  const buttons = renderer.root
    .findByType(NavBar)
    .findAllByType(GlassSurface)
    .map((glass) => [
      ...glass.findAllByType(NavBarButton),
      ...glass.findAllByType(MobileSessionTabsButton)
    ])
    .filter((group) => group.length > 0)
  expect(buttons.map((group) => group.length)).toEqual([1, 1, 1, 1])
  for (const [button] of buttons) {
    act(() => button.props.onPress())
  }
  expect(openItems).toHaveBeenCalledWith({ tab: 'items' })
  expect(toggleTabs).toHaveBeenCalledOnce()
  expect(revealSidebar).toHaveBeenCalledOnce()
  expect(leave).toHaveBeenCalledOnce()
})

it('announces an outage once, keeping retry available when the composer cannot explain it', () => {
  visibleTabs = []
  const retry = vi.fn()
  let renderer!: ReactTestRenderer
  function Outage({
    readFailed = false,
    cold = false,
    offlinePage = false,
    locked = true,
    native = true,
    escalated = false,
    stalled = false,
    canRetry = true,
    brief = false
  }) {
    const controller = useMobileSessionController()
    return createElement(MobileSessionConnectionBanner, {
      connectionIssue: !stalled,
      controller: {
        ...controller,
        hostId: 'laptop',
        forceReconnectHost: retry,
        presentedConnState: stalled ? 'connected' : brief ? 'reconnecting' : 'disconnected',
        connectionStatusLabel: 'Laptop offline',
        showOfflineState: offlinePage,
        hostRequestStalled: stalled,
        showConnectionRetry: canRetry,
        statusDot: { state: 'disconnected' },
        showNativeChat: native,
        nativeChatOverlayInputLockReason: locked ? 'disconnected' : null,
        connectionEscalated: escalated,
        lastConnectedAt: cold ? null : 1000,
        nativeChatController: {
          ...controller.nativeChatController,
          nativeChatSession: {
            ...controller.nativeChatController.nativeChatSession,
            readFailedFinally: readFailed
          }
        }
      }
    })
  }
  act(() => {
    renderer = create(createElement(Outage, {}))
  })
  onTestFinished(() => {
    act(() => renderer.unmount())
  })
  const notices = () => renderer.root.findAll((node) => !!node.props.accessibilityLiveRegion)
  expect(notices()).toHaveLength(0)
  for (const props of [
    { readFailed: true },
    { cold: true },
    { locked: false },
    { native: false }
  ]) {
    act(() => renderer.update(createElement(Outage, props)))
    expect(notices()).toHaveLength(1)
    expect(JSON.stringify(renderer.toJSON())).toContain('Laptop offline')
  }
  act(() => notices()[0].findByProps({ accessibilityRole: 'button' }).props.onPress())
  expect(retry).toHaveBeenCalledWith('laptop')
  act(() => renderer.update(createElement(Outage, { cold: true, escalated: true })))
  expect(notices()).toHaveLength(0)
  act(() => renderer.update(createElement(Outage, { readFailed: true, offlinePage: true })))
  expect(notices()).toHaveLength(0)
  act(() => renderer.update(createElement(Outage, { native: false, brief: true, canRetry: false })))
  expect(notices()).toHaveLength(0)
  act(() => renderer.update(createElement(Outage, { native: false, canRetry: false })))
  expect(notices()).toHaveLength(1)
  expect(renderer.root.findAllByProps({ accessibilityRole: 'button' })).toHaveLength(0)
  act(() => renderer.update(createElement(Outage, { native: false, brief: true })))
  expect(notices()).toHaveLength(1)
  act(() =>
    renderer.update(
      createElement(Outage, { native: false, brief: true, canRetry: false, escalated: true })
    )
  )
  expect(notices()[0].props.accessibilityLiveRegion).toBe('assertive')
  act(() => renderer.update(createElement(Outage, { stalled: true })))
  expect(JSON.stringify(renderer.toJSON())).toContain('Waiting for host')
  expect(renderer.root.findAllByProps({ accessibilityRole: 'button' })).toHaveLength(0)
})
