import { afterEach, expect, it, vi } from 'vitest'
import type { RemotePath, RemoteRtcFactory } from './contract'
import type { IceServers } from './control-api'
import { negotiate } from './control-protocol'
import { negotiateTransport } from './control-rtc'
import { nominatedPath } from './rtc-path'

const ack = {
  protocol: 1,
  serverVersion: '1.0.0',
  connectionSessionId: 'session',
  heartbeatIntervalMs: 25000,
  maxControlFrameBytes: 65536,
  maxRelayFrameBytes: 1048576,
  webrtcFallbackTimeoutMs: 12000
}
const paths: RemotePath[] = ['p2p', 'turn', 'relay']
const stun = { urls: ['stun:example.org:3478'] }
const turn = { urls: ['turn:example.org:3478'], username: 'bounded', credential: 'temporary' }
const sdp = 'v=0\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n'

function endpoint(
  role: 'host' | 'client',
  options: {
    dialDeadlineMs?: number
    paths?: RemotePath[]
    webrtcFallbackTimeoutMs?: number
    ice?: (signal: AbortSignal) => Promise<IceServers>
  } = {}
) {
  const attempts: Parameters<RemoteRtcFactory>[0][] = []
  const receive = vi.fn()
  const closed = vi.fn()
  const ready = vi.fn()
  const failed = vi.fn()
  const signal = vi.fn()
  const transport = negotiateTransport({
    role,
    dialDeadlineMs: options.dialDeadlineMs,
    ...negotiate(
      {
        ...ack,
        webrtcFallbackTimeoutMs: options.webrtcFallbackTimeoutMs ?? ack.webrtcFallbackTimeoutMs,
        capabilities: (options.paths ?? paths).map((path) => `transport.${path}`)
      },
      paths
    ),
    rtc(options) {
      attempts.push(options)
      return { receive, close: closed, send: vi.fn() }
    },
    ice: options.ice ?? (async () => [stun, turn]),
    signal,
    ready,
    failed,
    receive: vi.fn()
  })
  transport.start()
  return { transport, ready, closed, signal, receive, failed, attempts }
}

afterEach(() => {
  vi.useRealTimers()
})

it('uses only relay when the server omits capabilities or disables WebRTC', () => {
  expect(negotiate(ack, paths).paths).toEqual(['relay'])
  expect(negotiate({ ...ack, capabilities: ['transport.relay'] }, paths).paths).toEqual(['relay'])
  expect(
    negotiate(
      { ...ack, capabilities: ['transport.p2p', 'transport.relay'], webrtcEnabled: false },
      paths
    ).paths
  ).toEqual(['relay'])
})

it.each(['host', 'client'] as const)(
  'starts %s P2P without a TURN lookup when not negotiated',
  (role) => {
    const ice = vi.fn(async () => [turn])
    const side = endpoint(role, { paths: ['p2p', 'relay'], ice })
    expect(ice).not.toHaveBeenCalled()
    expect(side.attempts[0]).toMatchObject({ mode: 'p2p', iceServers: [] })
    side.transport.close()
  }
)

it('offers direct and TURN once and waits for the selected ICE pair on both sides', async () => {
  vi.useFakeTimers()
  const phone = endpoint('client')
  const desktop = endpoint('host')
  desktop.transport.handle({ type: 'signal.offer', payload: { sdp } })
  await vi.advanceTimersByTimeAsync(11999)
  expect(desktop.receive).toHaveBeenCalledWith({ type: 'signal.offer', payload: { sdp } })
  expect(phone.attempts.map((a) => a.iceServers)).toEqual([[stun, turn]])
  phone.attempts[0].onOpen('turn')
  expect(phone.signal.mock.calls).toEqual([['transport.selected', { transport: 'turn' }]])
  desktop.transport.handle({ type: 'transport.selected', payload: { transport: 'turn' } })
  expect(desktop.ready).not.toHaveBeenCalled()
  desktop.attempts[0].onOpen()
  desktop.transport.handle({ type: 'transport.selected', payload: { transport: 'relay' } })
  expect(desktop.ready.mock.calls).toEqual([['turn']])
  phone.transport.close()
  desktop.transport.close()
})

it('falls back to relay without a second offer and ignores late ICE completion', async () => {
  vi.useFakeTimers()
  const phone = endpoint('client')
  await vi.advanceTimersByTimeAsync(12000)
  phone.attempts[0].onOpen('p2p')
  phone.attempts[0].signal({ type: 'signal.ice', payload: { candidate: {} } })
  expect(phone.signal.mock.calls).toEqual([['transport.selected', { transport: 'relay' }]])
  expect(phone.ready.mock.calls).toEqual([['relay']])
  expect(phone.attempts).toHaveLength(1)
  expect(phone.closed).toHaveBeenCalledOnce()
  phone.transport.close()
})

it('aborts an outstanding ICE request in time for the relay handshake and ignores its late reply', async () => {
  vi.useFakeTimers()
  const dialDeadlineMs = Date.now() + 65_000
  await vi.advanceTimersByTimeAsync(52_000)
  const ice = Promise.withResolvers<IceServers>()
  const aborted = vi.fn()
  const phone = endpoint('client', {
    dialDeadlineMs,
    webrtcFallbackTimeoutMs: 65_000,
    ice(signal) {
      signal.addEventListener('abort', aborted)
      return ice.promise
    }
  })
  await vi.advanceTimersByTimeAsync(3_000)
  expect(phone.ready.mock.calls).toEqual([['relay']])
  expect(aborted).toHaveBeenCalledOnce()
  ice.resolve([stun, turn])
  await vi.advanceTimersByTimeAsync(10_000)
  expect(phone.attempts).toEqual([])
  expect(phone.signal.mock.calls).toEqual([['transport.selected', { transport: 'relay' }]])
  phone.transport.close()
})

it('goes straight to relay when admission consumed the RTC budget', () => {
  vi.useFakeTimers()
  const phone = endpoint('client', { dialDeadlineMs: Date.now() + 9_000 })
  expect(phone.ready.mock.calls).toEqual([['relay']])
  phone.transport.close()
})

it('classifies the selected pair, including TURN on only the remote side', () => {
  const stats = new Map<string, unknown>([
    ['pair', { type: 'candidate-pair', localCandidateId: 'a', remoteCandidateId: 'b' }],
    ['transport', { type: 'transport', selectedCandidatePairId: 'pair' }],
    ['a', { candidateType: 'host' }],
    ['b', { candidateType: 'relay' }]
  ])
  expect(nominatedPath(stats)).toBe('turn')
  const diagnose = vi.fn()
  const competing = new Map<string, unknown>([
    [
      'stale',
      { type: 'candidate-pair', nominated: true, localCandidateId: 'a', remoteCandidateId: 'a' }
    ],
    ...stats
  ])
  competing.set('a', { candidateType: 'host', address: '192.0.2.1', usernameFragment: 'private' })
  expect(nominatedPath(competing, diagnose)).toBe('turn')
  expect(diagnose).toHaveBeenCalledExactlyOnceWith({
    event: 'pair',
    local: 'host',
    remote: 'relay'
  })
  stats.set('b', { candidateType: 'srflx' })
  expect(nominatedPath(stats)).toBe('p2p')
  stats.delete('transport')
  expect(() => nominatedPath(stats)).toThrow()
  stats.set('pair', {
    type: 'candidate-pair',
    nominated: true,
    localCandidateId: 'a',
    remoteCandidateId: 'b'
  })
  stats.set('a', { candidateType: 'relay' })
  expect(nominatedPath(stats)).toBe('turn')
  stats.set('a', { candidateType: 'prflx' })
  expect(nominatedPath(stats)).toBe('p2p')
  stats.set('b', { candidateType: 'untrusted' })
  diagnose.mockClear()
  expect(() => nominatedPath(stats, diagnose)).toThrow('No nominated ICE pair')
  expect(diagnose).toHaveBeenCalledExactlyOnceWith({
    event: 'pair',
    local: 'prflx',
    remote: 'unknown'
  })
})
