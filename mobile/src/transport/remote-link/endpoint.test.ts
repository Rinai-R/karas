import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { FakeSession } from '../connection/mobile-endpoint-supervisor-test-fakes'
import { createStableLogicalRpcClient } from '../connection/stable-logical-rpc-client'
import { remoteEndpoint } from './endpoint'
import { dialRemote } from './dial'

vi.mock('../../host-credentials/remote-binding', () => ({
  readRemoteBinding: async () => ({ local: { deviceId: 'phone' } })
}))
vi.mock('../encryption/mobile-device-key-auth-session', () => ({
  prepareMobileDeviceKeyAuthSession: vi.fn()
}))
vi.mock('./dial', () => ({
  dialRemote: vi.fn(),
  LAN_HEAD_START_MS: 2500,
  REMOTE_AUTH_TIMEOUT_MS: 90000
}))

function setup() {
  const host = {
    id: 'one',
    name: 'Desktop',
    deviceToken: 'ticket',
    publicKeyB64: 'key',
    endpoint: 'ws://192.168.1.2:8000',
    lastConnected: 0
  }
  const lan = new FakeSession('connecting')
  const remote = Object.assign(new FakeSession('connecting'), {
    getActivePath: () => 'turn' as const
  })
  const replacement = new FakeSession('connecting')
  const logical = createStableLogicalRpcClient(lan, 'lan')
  vi.mocked(dialRemote).mockReturnValue(remote)
  const onLog = vi.fn()
  const owner = remoteEndpoint({
    host,
    logical,
    endpoint: () => host.endpoint,
    openDirect: () => replacement,
    onLog
  })
  void owner.start()
  return { owner, lan, remote, replacement, logical, onLog }
}

describe('remote endpoint lifecycle', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.clearAllMocks()
  })

  it('keeps a reachable desktop local without contacting the remote server', async () => {
    const { owner, lan } = setup()
    lan.publishState('connected')
    await vi.advanceTimersByTimeAsync(30000)
    expect(dialRemote).not.toHaveBeenCalled()
    owner.stop()
  })

  it('falls back when LAN hangs and keeps the remote session until LAN authenticates again', async () => {
    const { owner, lan, remote, replacement, logical } = setup()
    await vi.advanceTimersByTimeAsync(2500)
    expect(logical.getPendingPath()).toBe('remote')
    expect(lan.close).not.toHaveBeenCalled()
    remote.publishState('connected')
    await vi.advanceTimersByTimeAsync(0)
    expect(lan.close).toHaveBeenCalledTimes(1)
    expect(logical.getActivePath()).toBe('turn')
    owner.nudge('network-change')
    await vi.advanceTimersByTimeAsync(0)
    expect(remote.close).not.toHaveBeenCalled()
    replacement.publishState('connected')
    await vi.advanceTimersByTimeAsync(0)
    expect(logical.getActivePath()).toBe('lan')
    expect(remote.close).toHaveBeenCalledTimes(1)
    owner.stop()
  })

  it('withdraws a losing remote candidate when LAN finishes authenticating', async () => {
    const { owner, lan, remote, logical } = setup()
    await vi.advanceTimersByTimeAsync(2500)
    lan.publishState('connected')
    await vi.advanceTimersByTimeAsync(0)
    expect(remote.close).toHaveBeenCalledTimes(1)
    expect(logical.getActivePath()).toBe('lan')
    expect(lan.close).not.toHaveBeenCalled()
    owner.stop()
  })

  it('closes a pending fallback on background and stops retries for revoked access', async () => {
    const { owner, remote, onLog } = setup()
    await vi.advanceTimersByTimeAsync(2500)
    owner.setForeground(false)
    expect(onLog).toHaveBeenCalledWith(
      expect.objectContaining({ message: 'remote.suspended app-background' })
    )
    await vi.advanceTimersByTimeAsync(90000)
    expect(remote.close).toHaveBeenCalledTimes(1)
    expect(dialRemote).toHaveBeenCalledTimes(1)
    owner.setForeground(true)
    await vi.advanceTimersByTimeAsync(2500)
    const reset = vi.fn()
    vi.mocked(dialRemote).mock.calls.at(-1)?.[0].onTerminal(reset)
    await vi.advanceTimersByTimeAsync(90000)
    expect(dialRemote).toHaveBeenCalledTimes(2)
    expect(reset).not.toHaveBeenCalled()
    owner.stop()
    expect(reset).toHaveBeenCalledTimes(1)
  })
})
