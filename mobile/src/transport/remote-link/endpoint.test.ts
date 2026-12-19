import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { FakeSession } from '../connection/mobile-endpoint-supervisor-test-fakes'
import { createStableLogicalRpcClient } from '../connection/stable-logical-rpc-client'
import { readRemoteBinding } from '../../host-credentials/remote-binding'
import { RELAY_BACKGROUND_GRACE_MS } from '../relay/mobile-relay-background-grace'
import { remoteEndpoint } from './endpoint'
import { dialRemote } from './dial'
import { shouldPreserveActiveRelay } from '../relay/relay-reconnect-preservation'

vi.mock('../../host-credentials/remote-binding', () => ({
  readRemoteBinding: vi.fn(async () => ({ local: { deviceId: 'phone' } }))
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
    expect(vi.getTimerCount()).toBe(0)
    expect(reset).not.toHaveBeenCalled()
    owner.stop()
    expect(reset).toHaveBeenCalledTimes(1)
  })

  it('starts remote alongside a stalled LAN and lets only an authenticated path win', async () => {
    const { owner, remote, lan, logical } = setup()
    await vi.advanceTimersByTimeAsync(0)
    expect(dialRemote).toHaveBeenCalledOnce()
    remote.publishState('handshaking')
    expect(lan.close).not.toHaveBeenCalled()
    remote.publishState('connected')
    await vi.advanceTimersByTimeAsync(0)
    expect(logical.getActivePath()).toBe('turn')
    expect(lan.close).toHaveBeenCalledOnce()
    const entry = {
      client: logical,
      clientId: 'c1',
      refCount: 1,
      unsubState: vi.fn(),
      unsubConnectionPath: vi.fn()
    }
    expect(shouldPreserveActiveRelay({ ...entry, state: 'connected' }, logical)).toBe(true)
    expect(shouldPreserveActiveRelay({ ...entry, state: 'disconnected' }, logical)).toBe(false)
    logical.setPairingRejected(true)
    expect(shouldPreserveActiveRelay({ ...entry, state: 'connected' }, logical)).toBe(false)
    owner.stop()
  })

  it('reuses a live remote session on brief background returns and cancels the old expiry', async () => {
    const { owner, remote, logical } = setup()
    await vi.advanceTimersByTimeAsync(0)
    remote.publishState('connected')
    await vi.advanceTimersByTimeAsync(0)
    const generation = logical.getGeneration()
    owner.setForeground(false)
    await vi.advanceTimersByTimeAsync(5_000)
    owner.setForeground(true)
    await vi.advanceTimersByTimeAsync(RELAY_BACKGROUND_GRACE_MS)
    expect(logical.getGeneration()).toBe(generation)
    expect(logical.getState()).toBe('connected')
    expect(dialRemote).toHaveBeenCalledOnce()
    expect(remote.close).not.toHaveBeenCalled()
    owner.stop()
  })

  it.each(['lan', 'remote', 'simultaneous'])(
    'cuts over once after background suspension (%s wins)',
    async (winner) => {
      const { owner, remote, logical, replacement } = setup()
      await vi.advanceTimersByTimeAsync(0)
      remote.publishState('connected')
      await vi.advanceTimersByTimeAsync(0)
      owner.setForeground(false)
      await vi.advanceTimersByTimeAsync(RELAY_BACKGROUND_GRACE_MS)
      expect(remote.close).toHaveBeenCalledOnce()
      expect(logical.getState()).toBe('disconnected')
      const generation = logical.getGeneration()
      const resumed = new FakeSession('connecting')
      vi.mocked(dialRemote).mockReturnValueOnce(resumed)
      owner.setForeground(true)
      await vi.advanceTimersByTimeAsync(0)
      expect(dialRemote).toHaveBeenCalledTimes(2)
      if (winner !== 'remote') {
        replacement.publishState('connected')
      }
      if (winner !== 'lan') {
        resumed.publishState('connected')
      }
      await vi.advanceTimersByTimeAsync(0)
      expect(logical.getGeneration()).toBe(generation + 1)
      expect(logical.getState()).toBe('connected')
      if (winner !== 'simultaneous') {
        expect(logical.getActivePath()).toBe(winner)
      }
      const localWon = logical.getActivePath() === 'lan'
      expect((localWon ? resumed : replacement).close).toHaveBeenCalledOnce()
      expect((localWon ? replacement : resumed).close).not.toHaveBeenCalled()
      owner.stop()
      expect(vi.getTimerCount()).toBe(0)
    }
  )

  it('expedites a failed keychain read on resume without reviving a stopped endpoint', async () => {
    vi.mocked(readRemoteBinding).mockRejectedValueOnce(new Error('locked'))
    const { owner, onLog } = setup()
    await vi.advanceTimersByTimeAsync(0)
    expect(onLog).toHaveBeenCalledWith(expect.objectContaining({ code: 'remote-dial-failed' }))
    owner.nudge('app-resume')
    await vi.advanceTimersByTimeAsync(0)
    expect(dialRemote).toHaveBeenCalledOnce()
    owner.stop()
    await vi.advanceTimersByTimeAsync(100_000)
    expect(dialRemote).toHaveBeenCalledOnce()
    expect(vi.getTimerCount()).toBe(0)
  })

  it('does not start or retry remote work without demand or after authentication refusal', async () => {
    const { owner, lan, remote } = setup()
    owner.setHeld(false)
    owner.nudge('app-resume')
    await vi.advanceTimersByTimeAsync(30_000)
    expect(dialRemote).not.toHaveBeenCalled()
    owner.setHeld(true)
    await vi.advanceTimersByTimeAsync(0)
    expect(dialRemote).toHaveBeenCalledOnce()
    lan.publishState('auth-failed')
    await vi.advanceTimersByTimeAsync(0)
    expect(remote.close).toHaveBeenCalledOnce()
    owner.nudge('network-change')
    await vi.advanceTimersByTimeAsync(100_000)
    expect(remote.close).toHaveBeenCalledOnce()
    expect(dialRemote).toHaveBeenCalledOnce()
    owner.stop()
  })

  it('keeps a live remote path during a failed LAN return and retries LAN later', async () => {
    const { owner, remote, replacement, logical } = setup()
    await vi.advanceTimersByTimeAsync(0)
    remote.publishState('connected')
    await vi.advanceTimersByTimeAsync(32_500)
    expect(replacement.close).toHaveBeenCalledOnce()
    expect(remote.close).not.toHaveBeenCalled()
    expect(logical.getActivePath()).toBe('turn')
    await vi.advanceTimersByTimeAsync(30_000)
    replacement.publishState('connected')
    await vi.advanceTimersByTimeAsync(0)
    expect(logical.getActivePath()).toBe('lan')
    expect(remote.close).toHaveBeenCalledOnce()
    owner.stop()
  })

  it('allows LAN recovery after remote access is revoked without redialing the revoked binding', async () => {
    const { owner, remote, replacement, logical } = setup()
    await vi.advanceTimersByTimeAsync(0)
    remote.publishState('connected')
    await vi.advanceTimersByTimeAsync(0)
    const reset = vi.fn()
    vi.mocked(dialRemote).mock.calls[0]![0].onTerminal(reset)
    await vi.advanceTimersByTimeAsync(0)
    expect(logical.getState()).toBe('disconnected')
    replacement.publishState('connected')
    await vi.advanceTimersByTimeAsync(0)
    expect(logical.getActivePath()).toBe('lan')
    expect(dialRemote).toHaveBeenCalledOnce()
    owner.stop()
    expect(reset).toHaveBeenCalledOnce()
  })

  it('coalesces network hints until a stalled negotiation needs replacing', async () => {
    const { owner, remote } = setup()
    await vi.advanceTimersByTimeAsync(14_999)
    owner.nudge('network-change')
    expect(remote.close).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    owner.nudge('network-change')
    await vi.advanceTimersByTimeAsync(1)
    expect(remote.close).toHaveBeenCalledOnce()
    expect(dialRemote).toHaveBeenCalledTimes(2)
    owner.stop()
  })
})
