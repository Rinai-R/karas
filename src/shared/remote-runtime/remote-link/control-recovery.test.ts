import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { RemoteControlSocket } from './contract'
import { openRemoteControl } from './control'
import { classifyControlClose } from './control-close'
import { createLease } from './control-lease'
import { encodeFrame, initialLimits, type Payload } from './control-protocol'
import { uuidV7 } from './pairing-encoding'
import { newIdentity } from './pairing-wire'

beforeEach(() => {
  vi.useFakeTimers()
})
afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

it.each([
  [4009, 'server shutdown', 'shutdown'],
  [4001, 'server shutdown', 'shutdown'],
  [1013, 'server shutdown', 'shutdown'],
  [1013, 'AUTH_INVALID', 'transient'],
  [4001, 'CONNECTION_FAILED', 'heartbeat'],
  [4009, 'heartbeat timeout', 'heartbeat'],
  [1013, 'rediscover gateway', 'rediscover'],
  [4009, 'rediscover gateway', 'rejected'],
  [4003, 'server shutdown', 'replaced'],
  [4004, 'server shutdown', 'revoked'],
  [4001, 'AUTH_INVALID', 'refresh'],
  [4002, '', 'refresh'],
  [4011, '', 'rejected']
] as const)('classifies %i %s as %s', (code, reason, expected) => {
  expect(classifyControlClose(code, reason)).toBe(expected)
})

function controller() {
  const local = newIdentity()
  const binding = {
    local,
    peer: newIdentity(),
    server: 'https://account.example.test',
    tokens: {
      accessToken: uuidV7(),
      refreshToken: uuidV7(),
      accessTokenExpiresAt: Date.now() + 3600000,
      refreshTokenExpiresAt: Date.now() + 7200000
    }
  }
  const closed = vi.fn()
  const saved = vi.fn()
  const addresses: string[] = []
  const sockets: RemoteControlSocket[] = []
  let sequence = 0
  const request = vi.fn(async () => {
    const host = `route-${++sequence}.example.test`
    return Response.json({
      lane: 'standard',
      apiBaseUrl: `https://${host}`,
      deviceWsUrl: `wss://${host}/ws/v1/connect`
    })
  })
  vi.stubGlobal('fetch', request)
  async function start() {
    const dispose = openRemoteControl({
      role: 'host',
      binding,
      saveTokens: saved,
      onClose: closed,
      onLink: vi.fn(),
      socket(url) {
        addresses.push(url)
        const socket = {
          send: vi.fn(),
          close: vi.fn(),
          onOpen: vi.fn(),
          onText: vi.fn(),
          onClose: vi.fn()
        }
        sockets.push(socket)
        return socket
      }
    })
    await vi.advanceTimersByTimeAsync(0)
    return dispose
  }
  function acknowledge() {
    sockets[0].onOpen()
    sockets[0].onText(
      encodeFrame(
        'hello.ack',
        {
          ...initialLimits,
          protocol: 1,
          serverVersion: '1',
          connectionSessionId: 's',
          heartbeatIntervalMs: 25000
        },
        initialLimits
      )
    )
  }
  return { sockets, addresses, start, acknowledge, closed, saved, request }
}

it('rediscover clears the host route and never trusts a close reason as an address', async () => {
  const host = controller()
  await host.start()
  host.acknowledge()
  host.sockets[0].onClose(1013, 'rediscover gateway')
  expect(host.closed).toHaveBeenCalledWith('CONNECTION_FAILED')
  const dispose = await host.start()
  expect(host.addresses).toEqual([
    'wss://route-1.example.test/ws/v1/connect',
    'wss://route-2.example.test/ws/v1/connect'
  ])
  expect(host.saved).not.toHaveBeenCalled()
  dispose()
})

it('uses 30s initially, 10s on cached reconnect and rediscovers after a stalled hello', async () => {
  const host = controller()
  await host.start()
  await vi.advanceTimersByTimeAsync(29_999)
  expect(host.closed).not.toHaveBeenCalled()
  host.acknowledge()
  host.sockets[0].onClose(1006)
  await host.start()
  expect(host.request).toHaveBeenCalledOnce()
  await vi.advanceTimersByTimeAsync(9999)
  expect(host.closed).toHaveBeenCalledOnce()
  await vi.advanceTimersByTimeAsync(1)
  expect(host.closed).toHaveBeenLastCalledWith('CONNECTION_TIMEOUT')
  await host.start()
  expect(host.addresses[2]).toBe('wss://route-2.example.test/ws/v1/connect')
  await vi.advanceTimersByTimeAsync(30_000)
  expect(host.closed).toHaveBeenCalledTimes(3)
})

it.each([401, 403, 429, 4008, 4012, 1006, 502])(
  'handles a failed gateway handshake with status %i',
  async (status) => {
    const host = controller()
    await host.start()
    host.sockets[0].onClose(status)
    const dispose = await host.start()
    expect(host.request).toHaveBeenCalledTimes(status === 1006 || status === 502 ? 2 : 1)
    expect(host.saved).not.toHaveBeenCalled()
    dispose()
  }
)

it('backs off on a 1013 authorization race without refreshing or accepting stale callbacks', async () => {
  const host = controller()
  vi.spyOn(Math, 'random').mockReturnValue(0.5)
  const dispose = await host.start()
  host.sockets[0].onOpen()
  host.sockets[0].onClose(1013, 'AUTH_INVALID')
  await vi.advanceTimersByTimeAsync(7499)
  expect(host.sockets).toHaveLength(1)
  await vi.advanceTimersByTimeAsync(1)
  expect(host.sockets).toHaveLength(2)
  host.sockets[0].onClose(4004)
  expect(host.saved).not.toHaveBeenCalled()
  expect(host.closed).not.toHaveBeenCalled()
  dispose()
})

function leaseFixture() {
  const expired = vi.fn()
  const requests: Payload[] = []
  const healthy = vi.fn(() => true)
  const lease = createLease(
    'session',
    'initial',
    (type, payload) => {
      if (type === 'connection.lease.request') {
        requests.push(payload)
      }
    },
    healthy,
    expired
  )
  lease.start()
  function ack(index: number, overrides: Payload = {}) {
    lease.acknowledge({
      ...requests[index],
      ticket: `replacement-${index}`,
      leaseMs: 300000,
      ...overrides
    })
  }
  return { requests, expired, lease, ack, healthy }
}

it('requires a matched confirmation and refuses expired, stale or unhealthy recovery', async () => {
  const { lease, ack, requests, healthy } = leaseFixture()
  ack(0, { connectionId: 'other' })
  ack(0, { requestId: 'unknown' })
  ack(0, { ticket: '' })
  ack(0, { leaseMs: 300001 })
  await vi.advanceTimersByTimeAsync(30_000)
  ack(0)
  expect(lease.detach()).toBeUndefined()
  lease.resume()
  ack(1)
  expect(requests[2].ticket).toBe('initial')
  ack(2)
  await vi.advanceTimersByTimeAsync(25000)
  expect(requests[3].ticket).toBe('replacement-2')
  ack(3)
  ack(2)
  expect(lease.detach()).toBe('replacement-3')
  healthy.mockReturnValue(false)
  expect(lease.detach()).toBeUndefined()
  lease.close()
})

it('expires from the request time despite late confirmation and a successful control reconnect', async () => {
  const { lease, ack, expired } = leaseFixture()
  await vi.advanceTimersByTimeAsync(24000)
  ack(0)
  expect(lease.detach()).toBe('replacement-0')
  await vi.advanceTimersByTimeAsync(275999)
  lease.resume()
  expect(expired).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(1)
  expect(expired).toHaveBeenCalledOnce()
  ack(1)
  expect(lease.detach()).toBeUndefined()
})
