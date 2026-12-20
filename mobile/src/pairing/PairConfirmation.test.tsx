import { setStringAsync } from 'expo-clipboard'
import { createElement } from 'react'
import { act, create, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer'
import { afterEach, expect, it, vi } from 'vitest'
import { PairConfirmation } from './PairConfirmation'
import { startRemotePairing } from './remote-pairing'

vi.mock('expo-clipboard', () => ({ setStringAsync: vi.fn() }))
vi.mock('expo-router', () => ({ useFocusEffect: vi.fn(), useRouter: vi.fn() }))
vi.mock('react-native', () => ({
  View: 'View',
  Text: 'Text',
  ScrollView: 'ScrollView',
  KeyboardAvoidingView: 'KeyboardAvoidingView',
  Platform: { OS: 'android' },
  StyleSheet: { create: (styles: unknown) => styles, hairlineWidth: 1 }
}))
vi.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0 })
}))
vi.mock(
  'lucide-react-native',
  () => new Proxy({}, { get: (_, name) => String(name), has: () => true })
)
vi.mock('../components/MotionPressable', () => ({ MotionPressable: 'Pressable' }))
vi.mock('../../modules/karas-glass/src', () => ({ GlassTarget: 'View' }))
vi.mock('../components/glass/GlassSurface', () => ({ GlassSurface: 'View' }))
vi.mock('../components/feedback/MobileStateView', () => ({ MobileStateView: () => null }))
vi.mock('../session/native-chat/MobileNativeChatBackdrop', () => ({
  MobileNativeChatBackdrop: () => null
}))
vi.mock('../transport/connection/host-client-hooks', () => ({ useRefreshHostClient: vi.fn() }))
vi.mock('../onboarding/mobile-onboarding-plan', () => ({}))
vi.mock('../diagnostics/connection-diagnostics-report', () => ({}))
vi.mock('./pairing-visuals', () => ({ PairingProgress: 'Progress' }))
vi.mock('./pre-profile-pairing-coordinator', () => ({}))
vi.mock('./remote-pairing', () => ({ startRemotePairing: vi.fn() }))

let tree: ReactTestRenderer

afterEach(() => {
  act(() => tree.unmount())
  vi.useRealTimers()
  vi.clearAllMocks()
})

function verify() {
  vi.mocked(startRemotePairing).mockImplementation(({ showCode }) => {
    showCode('01234567')
    return { result: new Promise(() => {}), timedOut: false, dispose() {} }
  })
  act(() => {
    tree = create(
      createElement(PairConfirmation, {
        onCancel() {},
        routeState: {
          kind: 'ready',
          errorMessage: '',
          offer: {
            v: 2,
            scope: 'mobile',
            endpoint: 'ws://192.0.2.1:8000',
            deviceToken: 'invitation',
            publicKeyB64: 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=',
            remote: {
              server: 'https://example.com',
              ticket: 'ticket',
              host: { deviceId: 'desktop', identityKey: 'key' },
              expiresAt: Date.now() + 60_000
            }
          }
        }
      }),
      { createNodeMock: () => ({}) }
    )
  })
  const confirm = tree.root.find(
    (node) =>
      node.props.accessibilityRole === 'button' &&
      node.findAll((child) => child.children.includes('Pair with remote access')).length > 0
  )
  act(() => confirm.props.onPress())
  return tree.root
}

async function pressCopy(button: ReactTestInstance) {
  await act(async () => {
    button.props.onPress()
    await vi.dynamicImportSettled()
  })
}

it('leaves the backdrop visible behind the verification title without a divider', () => {
  const root = verify()
  const title = root.find((node) => node.children.includes('Confirm pairing'))
  const code = root.findByProps({ accessibilityLabel: '0 1 2 3 4 5 6 7' })
  for (
    let node = title.parent;
    node && !node.findAll((child) => child === code).length;
    node = node.parent
  ) {
    if (typeof node.type === 'string') {
      const style = Object.assign({}, ...[node.props.style].flat())
      expect(style.backgroundColor ?? 'transparent').toBe('transparent')
      expect(style.borderBottomWidth ?? 0).toBe(0)
    }
  }
  expect(root.findByProps({ accessibilityLabel: 'Back' }).props.accessibilityRole).toBe('button')
})

it('keeps the leading zero and excludes separators and invitation credentials from both copy paths', async () => {
  const root = verify()
  expect(setStringAsync).not.toHaveBeenCalled()
  const digits = root.findByProps({ accessibilityLabel: '0 1 2 3 4 5 6 7' })
  expect(digits.props.selectable).toBe(true)
  expect(digits.children.join('')).toBe('01234567')
  let clipboard = ''
  vi.mocked(setStringAsync).mockImplementation(async (value) => {
    clipboard = value
    return true
  })
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const copy = root.findByProps({ accessibilityLabel: 'Copy' })
  await pressCopy(copy)
  expect(clipboard).toBe('01234567')
  expect(copy.props.accessibilityLabel).toBe('Copied')
  act(() => {
    vi.advanceTimersByTime(2000)
  })
  expect(copy.props.accessibilityLabel).toBe('Copy')
})

it('allows retry after the pasteboard refuses a write and only confirms an accepted write', async () => {
  const root = verify()
  vi.mocked(setStringAsync).mockResolvedValueOnce(false).mockResolvedValueOnce(true)
  const copy = root.findByProps({ accessibilityLabel: 'Copy' })
  await pressCopy(copy)
  expect(copy.props.accessibilityLabel).toBe('Copy')
  expect(root.findByProps({ accessibilityRole: 'alert' }).children).toEqual(["Couldn't copy"])
  await pressCopy(copy)
  expect(copy.props.accessibilityLabel).toBe('Copied')
  expect(root.findAllByProps({ accessibilityRole: 'alert' })).toHaveLength(0)
})
