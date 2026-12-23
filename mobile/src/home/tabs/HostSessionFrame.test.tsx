import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { expect, it, onTestFinished, vi } from 'vitest'
import type { ConnectionState } from '../../transport/connection/connection-state'
import { HostSessionFrame } from './HostSessionFrame'
import { takeHomeTab } from './home-tabs'
import { MobileHomeTabBar } from './MobileHomeTabBar'

let state: ConnectionState
const dismissTo = vi.fn()
const dismissKeyboard = vi.fn()
vi.mock('expo-router', () => ({ useRouter: () => ({ dismissTo }) }))
vi.mock('react-native-gesture-handler', () => ({ GestureHandlerRootView: 'GestureRoot' }))
vi.mock('react-native', () => ({
  Keyboard: { dismiss: () => dismissKeyboard() },
  StyleSheet: { create: Object, absoluteFill: {} },
  View: 'View'
}))
vi.mock('react-native-safe-area-context', () => ({ useSafeAreaInsets: () => ({ bottom: 30 }) }))
vi.mock('../../platform/host-os', () => ({ hostOs: () => 'android' }))
vi.mock('../../platform/keyboard/keyboard-occlusion', () => ({ useKeyboardOcclusion: () => 310 }))
vi.mock('../../../modules/karas-glass/src', () => ({ GlassTarget: 'Target' }))
vi.mock('../../transport/connection/host-client-hooks', () => ({
  useHostClient: () => ({ state })
}))
vi.mock('../../theme/use-mobile-color-scheme', () => ({ useMobileColors: () => ({}) }))
vi.mock('../../theme/mobile-theme', () => ({ spacing: { md: 12, sm: 8 } }))
vi.mock('react-native-reanimated', () => ({ Easing: { bezier: vi.fn() } }))
vi.mock('./MobileHomeTabBar', () => ({
  BAR_HEIGHT: 56,
  dockStyles: {},
  MobileHomeTabBar: 'HomeTabs'
}))

function mount(pathname: string, hostId?: string) {
  let renderer!: ReactTestRenderer
  const render = () => (
    <HostSessionFrame pathname={pathname} hostId={hostId}>
      Transcript
    </HostSessionFrame>
  )
  act(() => {
    renderer = create(render())
  })
  onTestFinished(() => {
    act(() => renderer.unmount())
  })
  return {
    bars: () => renderer.root.findAllByType(MobileHomeTabBar),
    change(next: ConnectionState) {
      state = next
      act(() => renderer.update(render()))
    }
  }
}

it.each(['/h/laptop', '/h/laptop/session/chat', '/h/laptop/group/chat'])(
  'keeps %s navigation usable through a network change',
  (route) => {
    state = 'connected'
    dismissKeyboard.mockClear()
    const screen = mount(route, 'laptop')
    expect(screen.bars()).toHaveLength(0)
    screen.change('reconnecting')
    expect(dismissKeyboard).toHaveBeenCalledOnce()
    expect(screen.bars()).toHaveLength(1)
    for (const next of ['disconnected', 'connecting', 'handshaking', 'auth-failed'] as const) {
      screen.change(next)
      const [bar] = screen.bars()
      expect(bar.parent?.parent?.props.style[1].bottom).toBe(340)
      expect(bar.props.tabs).toEqual(['bots', 'computers', 'automations', 'settings'])
      for (const homeTab of ['computers', 'settings', 'automations', 'bots']) {
        bar.props.onSelect(homeTab)
        expect(dismissTo).toHaveBeenLastCalledWith('/')
        expect(takeHomeTab()).toBe(homeTab)
        expect(takeHomeTab()).toBeUndefined()
      }
    }
    screen.change('connected')
    expect(screen.bars()).toHaveLength(0)
  }
)

it('leaves host details and unresolved routes to their own navigation', () => {
  state = 'disconnected'
  expect(mount('/h/laptop/edit', 'laptop').bars()).toHaveLength(0)
  expect(mount('/h/laptop/history', 'laptop').bars()).toHaveLength(0)
  expect(mount('/h/laptop/session/chat').bars()).toHaveLength(0)
})
