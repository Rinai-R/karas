import { expect, it, vi } from 'vitest'
import type { HostProfile } from '../../host-catalog/host-profile'
import { openHostLogicalClient } from './host-logical-client'
import { FakeSession } from './mobile-endpoint-supervisor-test-fakes'
import { dialRemote } from '../remote-link/dial'
import { RELAY_BACKGROUND_GRACE_MS } from '../relay/mobile-relay-background-grace'

const app = vi.hoisted(() => ({ state: 'active', change: (_state: string) => {} }))
vi.mock('react-native', () => ({
  Platform: { OS: 'ios' },
  AppState: {
    get currentState() {
      return app.state
    },
    addEventListener: (_type: string, listener: (state: string) => void) => {
      app.change = (state) => {
        app.state = state
        listener(state)
      }
      return { remove: vi.fn() }
    }
  }
}))
vi.mock('../../bots/kept-server-bot-listings', () => ({ setKeptBotsRevoked: vi.fn() }))
vi.mock('../../device-store/device-store', () => ({
  processDeviceStore: () => ({ fenceHostCache: vi.fn() })
}))
vi.mock('../../host-catalog/host-store', () => ({ peekHosts: () => [] }))
vi.mock('./host-path-memory', () => ({}))
vi.mock('../../host-credentials/pairing-keychain', () => ({}))
vi.mock('../../host-credentials/remote-binding', () => ({
  readRemoteBinding: async () => ({ local: { deviceId: 'phone' } })
}))
vi.mock('../../pairing/mobile-host-device-key-migration', () => ({
  watchHostDeviceKeyMigration: () => () => {}
}))
vi.mock('../encryption/mobile-device-key-auth-session', () => ({}))
vi.mock('../rpc/direct-rpc-connect', () => ({}))
vi.mock('../remote-link/dial', () => ({
  dialRemote: vi.fn(),
  LAN_HEAD_START_MS: 2_500,
  REMOTE_AUTH_TIMEOUT_MS: 90_000
}))

it('preserves a remote session across inactive and brief background, suspending only after background grace', async () => {
  vi.useFakeTimers()
  const host: HostProfile = {
    id: 'desktop',
    name: 'Desktop',
    endpoint: 'ws://127.0.0.1:6768',
    deviceToken: 'ticket',
    publicKeyB64: 'key',
    lastConnected: 0,
    remoteAccess: true
  }
  vi.mocked(dialRemote).mockImplementation(() => new FakeSession('connected'))
  const client = openHostLogicalClient(host, vi.fn())
  try {
    await vi.advanceTimersByTimeAsync(0)
    expect(client.getState()).toBe('connected')
    const generation = client.getGeneration?.()
    app.change('inactive')
    app.change('active')
    await vi.advanceTimersByTimeAsync(5_000)
    expect(client.getState()).toBe('connected')
    expect(client.getGeneration?.()).toBe(generation)

    // Brief background switch (<30s) keeps the remote session alive without rebuilding.
    app.change('inactive')
    app.change('background')
    await vi.advanceTimersByTimeAsync(5_000)
    expect(client.getState()).toBe('connected')
    expect(client.getGeneration?.()).toBe(generation)
    app.change('active')
    await vi.advanceTimersByTimeAsync(0)
    expect(client.getState()).toBe('connected')
    expect(client.getGeneration?.()).toBe(generation)

    // Staying in background past grace suspends the session; queued page focus must not reopen it.
    app.change('inactive')
    app.change('background')
    await vi.advanceTimersByTimeAsync(RELAY_BACKGROUND_GRACE_MS)
    client.notifyForeground('focus')
    app.change('inactive')
    await vi.advanceTimersByTimeAsync(5_000)
    expect(client.getState()).toBe('disconnected')
    app.change('active')
    await vi.advanceTimersByTimeAsync(0)
    expect(client.getState()).toBe('connected')
    expect(client.getGeneration?.()).not.toBe(generation)
  } finally {
    client.close()
    vi.useRealTimers()
  }
})
