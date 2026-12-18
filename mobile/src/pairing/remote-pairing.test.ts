import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { pairPhone } from '../../../src/shared/remote-runtime/remote-link/pairing'
import { FakeSession } from '../transport/connection/mobile-endpoint-supervisor-test-fakes'
import { openAuthenticatedDirectEndpoint } from '../transport/relay/mobile-direct-endpoint-probe'
import { dialRemote } from '../transport/remote-link/dial'
import { startPreProfilePairing } from './pre-profile-pairing-coordinator'
import { startRemotePairing } from './remote-pairing'

vi.mock('../../../src/shared/remote-runtime/remote-link/pairing', () => ({ pairPhone: vi.fn() }))
vi.mock('../transport/rpc/direct-rpc-connect', () => ({ connect: vi.fn() }))
vi.mock('../transport/relay/mobile-direct-endpoint-probe', () => ({
  openAuthenticatedDirectEndpoint: vi.fn()
}))
vi.mock('../transport/remote-link/dial', () => ({
  dialRemote: vi.fn(),
  LAN_HEAD_START_MS: 2500,
  REMOTE_AUTH_TIMEOUT_MS: 90000
}))
vi.mock('./pre-profile-pairing-coordinator', () => ({ startPreProfilePairing: vi.fn() }))
vi.mock('./pre-profile-pairing-commit', () => ({
  assertPairingActive: (disposed: () => boolean) => {
    if (disposed()) {
      throw new Error('cancelled')
    }
  }
}))

const offer = {
  v: 2 as const,
  scope: 'mobile' as const,
  endpoint: 'ws://192.168.1.2:8000',
  deviceToken: 'ticket',
  publicKeyB64: 'desktop',
  remote: {
    server: 'https://example.com',
    ticket: 'scan',
    host: { deviceId: 'desktop', identityKey: 'key' },
    expiresAt: 50000
  }
}
const binding = {
  server: offer.remote.server,
  peer: offer.remote.host,
  local: { deviceId: 'phone', identityKey: 'local', privateKey: 'key' },
  tokens: {
    accessToken: 'access',
    accessTokenExpiresAt: 1,
    refreshToken: 'refresh',
    refreshTokenExpiresAt: 5
  }
}

describe('first remote pairing', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.clearAllMocks()
    vi.mocked(pairPhone).mockImplementation(async (_invite, show) => {
      show('01234567')
      return binding
    })
    vi.mocked(startPreProfilePairing).mockImplementation(({ offer, dependencies }) => {
      dependencies?.connectDirect?.(offer.endpoint, offer.deviceToken, offer.publicKeyB64)
      return { result: Promise.resolve({ hostId: 'paired' }), timedOut: false, dispose: vi.fn() }
    })
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('uses the new binding when the LAN cannot be reached', async () => {
    const showCode = vi.fn()
    vi.mocked(openAuthenticatedDirectEndpoint).mockResolvedValue(null)
    vi.mocked(dialRemote).mockReturnValue(new FakeSession('connected'))
    const attempt = startRemotePairing({ offer, showCode, onLog: vi.fn() })
    await vi.advanceTimersByTimeAsync(500)
    expect(openAuthenticatedDirectEndpoint).not.toHaveBeenCalled()
    expect(dialRemote).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(500)
    await attempt.result
    expect(showCode.mock.calls).toEqual([['01234567'], [null]])
    expect(dialRemote).toHaveBeenCalledWith(
      expect.objectContaining({
        binding,
        host: expect.objectContaining({ publicKeyB64: offer.publicKeyB64 })
      })
    )
    const committed = vi.mocked(startPreProfilePairing).mock.calls[0]?.[0]
    expect(committed?.offer).not.toHaveProperty('remote')
    expect(committed?.dependencies?.remoteBinding).toEqual(binding)
  })

  it('keeps LAN precedence and skips loopback endpoints on a phone', async () => {
    vi.mocked(openAuthenticatedDirectEndpoint).mockResolvedValue(new FakeSession('connected'))
    const options = { offer, showCode: vi.fn(), onLog: vi.fn() }
    const localAttempt = startRemotePairing(options)
    await vi.advanceTimersByTimeAsync(1000)
    await localAttempt.result
    expect(dialRemote).not.toHaveBeenCalled()
    const remoteAttempt = startRemotePairing({
      ...options,
      offer: { ...offer, endpoint: 'ws://127.0.0.1:8000' }
    })
    await vi.advanceTimersByTimeAsync(1000)
    await remoteAttempt.result
    expect(openAuthenticatedDirectEndpoint).toHaveBeenCalledTimes(1)
    expect(dialRemote).toHaveBeenCalledTimes(1)
  })

  it('does not consume the local ticket when cancelled while verifying', async () => {
    const attempt = startRemotePairing({ offer, showCode: vi.fn(), onLog: vi.fn() })
    attempt.dispose()
    await expect(attempt.result).rejects.toThrow('cancelled')
    expect(startPreProfilePairing).not.toHaveBeenCalled()
    expect(openAuthenticatedDirectEndpoint).not.toHaveBeenCalled()
  })
})
