import { createServer } from 'node:http'
import { setImmediate as nextTurn } from 'node:timers/promises'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { RemoteControlSocket, RemoteLink, RemoteTokens } from './contract'
import { openRemoteControl } from './control'
import type { Frame, Payload } from './control-protocol'
import { uuidV7 } from './pairing-encoding'
import { descriptor, newIdentity } from './pairing-wire'

const host = newIdentity()
const client = newIdentity()
const ack = {
  protocol: 1,
  serverVersion: 'self-hosted/0.1.0',
  connectionSessionId: uuidV7(),
  heartbeatIntervalMs: 25000,
  maxControlFrameBytes: 65536,
  maxRelayFrameBytes: 1048576,
  capabilities: ['transport.relay'],
  webrtcEnabled: false
}
const tokens = {
  accessToken: uuidV7(),
  accessTokenExpiresAt: Date.now() + 3600000,
  refreshToken: uuidV7(),
  refreshTokenExpiresAt: Date.now() + 86400000
}
const refreshed = { ...tokens, accessToken: uuidV7(), refreshToken: uuidV7() }
const resources: (() => void)[] = []
const requests: string[] = []
let server: string
let clientKey = client.identityKey

beforeEach(async () => {
  requests.length = 0
  clientKey = client.identityKey
  const api = createServer((req, res) => {
    if (req.url?.startsWith('/api/v1/routing/')) {
      res.writeHead(404).end()
      return
    }
    requests.push(req.url ?? '')
    res.setHeader('Content-Type', 'application/json')
    if (req.url === '/api/v1/auth/refresh' && req.method === 'POST') {
      res.end(JSON.stringify(refreshed))
      return
    }
    if (req.headers.authorization !== `Bearer ${tokens.accessToken}`) {
      res.writeHead(401).end()
      return
    }
    const device =
      req.url === `/api/v1/devices/${host.deviceId}`
        ? descriptor(host, 'host')
        : descriptor({ ...client, identityKey: clientKey }, 'client')
    res.end(JSON.stringify({ ...device, membershipId: uuidV7() }))
  })
  const { promise, resolve } = Promise.withResolvers<void>()
  api.listen(0, '127.0.0.1', resolve)
  await promise
  resources.push(() => {
    api.close()
    api.closeAllConnections()
  })
  const address = api.address()
  if (!address || typeof address === 'string') {
    throw new Error('Missing listener')
  }
  server = `http://127.0.0.1:${address.port}`
})

afterEach(() => {
  for (const dispose of resources.toReversed()) {
    dispose()
  }
  resources.length = 0
  vi.useRealTimers()
})

function start(role: 'host' | 'client') {
  const sockets: RemoteControlSocket[] = []
  const sent: Frame[] = []
  const links: RemoteLink[] = []
  const data: string[] = []
  const ended: string[] = []
  const saved: RemoteTokens[] = []
  const rtc = vi.fn(() => {
    throw new Error('Unexpected RTC attempt')
  })
  const diagnose = vi.fn()
  const close = openRemoteControl({
    diagnose,
    binding: {
      server,
      tokens,
      local: role === 'host' ? host : client,
      peer: role === 'host' ? client : host
    },
    role,
    rtc,
    async saveTokens(value) {
      saved.push(value)
    },
    socket(url) {
      expect(url).toBe(`${server.replace('http:', 'ws:')}/ws/v1/connect`)
      const socket: RemoteControlSocket = {
        onOpen: vi.fn(),
        onClose: vi.fn(),
        onText: vi.fn(),
        send(text) {
          sent.push(JSON.parse(text))
        },
        close() {
          socket.onClose()
        }
      }
      sockets.push(socket)
      queueMicrotask(() => socket.onOpen())
      return socket
    },
    onLink(link) {
      links.push(link)
      link.onData = (bytes) => data.push(new TextDecoder().decode(bytes))
    },
    onClose(reason) {
      ended.push(reason)
    }
  })
  resources.push(close)
  function receive(type: string, payload: Payload) {
    const socket = sockets.at(-1)
    if (!socket) {
      throw new Error('Missing control socket')
    }
    socket.onText(JSON.stringify({ v: 1, id: uuidV7(), timestamp: Date.now(), type, payload }))
  }
  async function next(type: string) {
    await vi.waitFor(() => expect(sent[0]?.type).toBe(type), { interval: 2 })
    const frame = sent.shift()
    if (!frame) {
      throw new Error('Missing frame')
    }
    return frame.payload
  }
  return { next, receive, links, sockets, sent, saved, ended, data, rtc, diagnose }
}

function incoming(connectionId: string) {
  return {
    connectionId,
    clientDeviceId: client.deviceId,
    clientIdentityKey: client.identityKey,
    authorization: 'account',
    preferredTransports: ['relay']
  }
}

it('negotiates only inline relay, waits for selection, then enforces encrypted packet order', async () => {
  const desktop = start('host')
  const phone = start('client')
  for (const side of [desktop, phone]) {
    expect((await side.next('hello')).capabilities).toEqual([
      'transport.p2p',
      'transport.turn',
      'transport.relay',
      'transport.relay.attach',
      'transport.relay.resume.v1',
      'transport.webrtc.resume.v1'
    ])
    side.receive('hello.ack', {
      ...ack,
      capabilities: ['transport.p2p', 'transport.turn', 'transport.relay']
    })
  }
  expect(await phone.next('connect.request')).toEqual({
    hostDeviceId: host.deviceId,
    preferredTransports: ['relay']
  })
  const id = uuidV7()
  desktop.receive('connect.incoming', incoming(id))
  phone.receive('connect.accepted', await desktop.next('connect.accepted'))
  const selection = await phone.next('transport.selected')
  desktop.receive('secure.handshake', await phone.next('secure.handshake'))
  expect(desktop.links).toEqual([])
  desktop.receive('transport.selected', selection)
  phone.receive('secure.handshake', await desktop.next('secure.handshake'))
  expect(phone.links[0].path).toBe('relay')
  expect(requests).toEqual([
    `/api/v1/devices/${host.deviceId}`,
    `/api/v1/devices/${client.deviceId}`
  ])
  expect(desktop.rtc).not.toHaveBeenCalled()
  expect(phone.rtc).not.toHaveBeenCalled()
  phone.links[0].send(new TextEncoder().encode('confidential'))
  const encrypted = await phone.next('relay')
  expect(encrypted).toMatchObject({ connectionId: id, targetDeviceId: host.deviceId, counter: 0 })
  expect(encrypted.ciphertext).not.toBe('Y29uZmlkZW50aWFs')
  desktop.receive('relay', encrypted)
  desktop.links[0].send(new TextEncoder().encode('reply'))
  phone.receive('relay', await desktop.next('relay'))
  expect(phone.data).toEqual(['reply'])
  const disconnected = vi.fn()
  desktop.links[0].onClose = disconnected
  desktop.receive('relay', encrypted)
  expect(desktop.data).toEqual(['confidential'])
  expect(disconnected).toHaveBeenCalledOnce()
  expect(desktop.ended).toEqual([])
  desktop.receive('connect.incoming', incoming(uuidV7()))
  await desktop.next('connect.accepted')
  phone.links[0].close()
  expect(phone.ended).toEqual(['CONNECTION_FAILED'])
})

it('rejects substituted identities from either the event or device endpoint and isolates stale errors', async () => {
  const desktop = start('host')
  await desktop.next('hello')
  desktop.receive('hello.ack', ack)
  const id = uuidV7()
  desktop.receive('connect.incoming', { ...incoming(id), clientIdentityKey: host.identityKey })
  expect(await desktop.next('connect.rejected')).toEqual({ connectionId: id })
  expect(requests).toEqual([])
  clientKey = host.identityKey
  desktop.receive('connect.incoming', incoming(id))
  expect(await desktop.next('connect.rejected')).toEqual({ connectionId: id })
  desktop.receive('error', { code: 'CONNECTION_REPLACED', connectionId: id })
  desktop.receive('ping', { nonce: 'alive' })
  expect(await desktop.next('pong')).toEqual({ nonce: 'alive' })
  desktop.sockets[0].onClose(4003)
  expect(desktop.ended).toEqual(['CONNECTION_REPLACED'])
})

it.each(['network', 'timeout', 'unavailable'] as const)(
  'keeps a rejected token retryable on %s',
  async (failure) => {
    const desktop = start('host')
    await desktop.next('hello')
    vi.useFakeTimers()
    const refresh = vi.spyOn(globalThis, 'fetch')
    resources.push(() => {
      refresh.mockRestore()
    })
    if (failure === 'network') {
      refresh.mockRejectedValueOnce(new TypeError('offline'))
    } else if (failure === 'timeout') {
      refresh.mockReturnValueOnce(new Promise<Response>(() => {}))
    } else {
      refresh.mockResolvedValueOnce(new Response(null, { status: 503 }))
    }
    desktop.receive('error', { code: 'TOKEN_EXPIRED' })
    await vi.advanceTimersByTimeAsync(12000)
    expect(desktop.ended).toEqual(['CONNECTION_FAILED'])
    expect(desktop.saved).toEqual([])
  }
)

it('rotates rejected tokens once, ignores stale socket callbacks and fails closed on another rejection', async () => {
  const desktop = start('host')
  expect((await desktop.next('hello')).accessToken).toBe(tokens.accessToken)
  desktop.receive('error', { code: 'TOKEN_EXPIRED' })
  expect((await desktop.next('hello')).accessToken).toBe(refreshed.accessToken)
  expect(desktop.saved).toEqual([refreshed])
  desktop.sockets[0].onClose(4003)
  expect(desktop.ended).toEqual([])
  desktop.sockets[1].onClose(4002)
  expect(desktop.ended).toEqual(['CONNECTION_FAILED'])
  expect(requests).toEqual(['/api/v1/auth/refresh'])
})

it('records the control disconnect code without logging untrusted socket reasons or identity', async () => {
  const desktop = start('host')
  await desktop.next('hello')
  desktop.sockets[0].onClose(1006, tokens.accessToken)
  expect(desktop.diagnose).toHaveBeenCalledExactlyOnceWith({
    event: 'control',
    state: 'closed',
    reason: 'control-lost',
    closeCode: 1006,
    elapsedMs: expect.any(Number)
  })
})

it('requires a matching heartbeat reply and rejects duplicate escaped routing fields', async () => {
  const desktop = start('host')
  const phone = start('client')
  await desktop.next('hello')
  await phone.next('hello')
  phone.sockets[0].onText(
    `{"v":1,"id":"1","timestamp":1,"type":"ping","\\u0074ype":"hello.ack","payload":${JSON.stringify(ack)}}`
  )
  expect(phone.ended).toEqual(['INVALID_MESSAGE'])
  vi.useFakeTimers()
  desktop.receive('hello.ack', ack)
  vi.advanceTimersByTime(25000)
  desktop.receive('pong', { nonce: desktop.sent[0].payload.nonce })
  vi.advanceTimersByTime(50000)
  expect(desktop.ended).toEqual([])
  desktop.receive('pong', { nonce: 'stale' })
  vi.advanceTimersByTime(25000)
  expect(desktop.ended).toEqual(['HEARTBEAT_TIMEOUT'])
  expect(desktop.diagnose.mock.calls.flat()).toMatchObject([
    { event: 'control', state: 'ready' },
    { event: 'heartbeat', rttMs: 0, missed: 0, intervalMs: 25000 },
    { event: 'heartbeat', missed: 1 },
    { event: 'heartbeat', missed: 2 },
    { event: 'control', state: 'closed', reason: 'local-timeout' }
  ])
  expect(JSON.stringify(desktop.diagnose.mock.calls)).not.toContain(desktop.sent[0].payload.nonce)
})

it('sends a heartbeat ping instead of falsely timing out when waking from OS sleep with zero outstanding pings', async () => {
  const desktop = start('host')
  await desktop.next('hello')
  vi.useFakeTimers()
  desktop.receive('hello.ack', ack)
  // Simulate an OS timer freeze where wall time jumps past 3x heartbeat before the interval fires once.
  const base = Date.now()
  vi.setSystemTime(base + 120_000)
  vi.advanceTimersByTime(25_000)
  expect(desktop.ended).toEqual([])
  expect(desktop.sent.at(-1)?.type).toBe('ping')
  desktop.receive('pong', { nonce: desktop.sent.at(-1)?.payload.nonce })
  vi.advanceTimersByTime(25_000)
  expect(desktop.ended).toEqual([])
})

it('starts client device verification in parallel with hello instead of waiting for hello.ack', async () => {
  const phone = start('client')
  await phone.next('hello')
  // Device verification already started right after hello was sent, before hello.ack arrives.
  await vi.waitFor(() => expect(requests).toEqual([`/api/v1/devices/${host.deviceId}`]), {
    interval: 2
  })
  phone.receive('hello.ack', ack)
  expect(await phone.next('connect.request')).toEqual({
    hostDeviceId: host.deviceId,
    preferredTransports: ['relay']
  })
  // No duplicate verification request after hello.ack.
  expect(requests).toEqual([`/api/v1/devices/${host.deviceId}`])
})

it('cancels a pending device lookup on close and never requests an unverified connection', async () => {
  const started = Promise.withResolvers<AbortSignal | null | undefined>()
  const request = Promise.withResolvers<Response>()
  const lookup = vi
    .spyOn(globalThis, 'fetch')
    .mockResolvedValueOnce(new Response(null, { status: 404 }))
    .mockImplementationOnce((_url, init) => {
      started.resolve(init?.signal)
      return request.promise
    })
  resources.push(() => lookup.mockRestore())
  const phone = start('client')
  await phone.next('hello')
  phone.receive('hello.ack', ack)
  const signal = await started.promise
  expect(phone.sent).toEqual([])
  phone.sockets[0].onClose(1006)
  expect(signal?.aborted).toBe(true)
  request.resolve(Response.json({ ...descriptor(host, 'host'), membershipId: uuidV7() }))
  await nextTurn()
  expect(phone.sent).toEqual([])
  expect(phone.ended).toEqual(['CONNECTION_FAILED'])
})
