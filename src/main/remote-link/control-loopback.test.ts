import { once } from 'node:events'
import { createServer, type Server } from 'node:http'
import { describe, expect, it, onTestFinished, vi } from 'vitest'
import { RTCPeerConnection } from 'werift'
import { WebSocketServer, type WebSocket } from 'ws'
import type {
  RemoteLink,
  RemoteOptions,
  RemoteRtcFactory
} from '../../shared/remote-runtime/remote-link/contract'
import { openRemoteControl } from '../../shared/remote-runtime/remote-link/control'
import {
  decodeFrame,
  encodeFrame,
  initialLimits,
  type Frame,
  type Payload
} from '../../shared/remote-runtime/remote-link/control-protocol'
import { uuidV7 } from '../../shared/remote-runtime/remote-link/pairing-encoding'
import { descriptor, newIdentity } from '../../shared/remote-runtime/remote-link/pairing-wire'
import { rtcConfiguration } from '../../shared/remote-runtime/remote-link/rtc-peer'
import { attachWeriftPeer } from './rtc'
import { DesktopControlSocket } from './sockets'

type Role = RemoteOptions['role']
type Path = 'p2p' | 'relay'

class Endpoint {
  readonly identity = newIdentity()
  readonly tokens = {
    accessToken: uuidV7(),
    accessTokenExpiresAt: Date.now() + 3600000,
    refreshToken: uuidV7(),
    refreshTokenExpiresAt: Date.now() + 86400000
  }
  ticket = uuidV7()
  readonly attachTicket = uuidV7()
  readonly controls: WebSocket[] = []
  readonly sockets: DesktopControlSocket[] = []
  readonly data: WebSocket[] = []
  readonly links: RemoteLink[] = []
  readonly received: string[] = []
  readonly counters: number[] = []
  confirmed = 0
  readonly ready = vi.fn()
  readonly ended = vi.fn()
  readonly disconnected = vi.fn()
  readonly saveTokens = vi.fn<RemoteOptions['saveTokens']>()

  readonly role: Role

  constructor(role: Role) {
    this.role = role
  }
}

function send(socket: WebSocket, type: string, payload: Payload) {
  socket.send(encodeFrame(type, payload, initialLimits))
}

function address(server: WebSocketServer | Server) {
  const bound = server.address()
  if (!bound || typeof bound === 'string') {
    throw new Error('Missing loopback address')
  }
  return `127.0.0.1:${bound.port}`
}

function interrupt(side: Endpoint, code: number, reason: string) {
  const socket = side.sockets[0]
  const closed = socket.onClose
  socket.onClose = (...args) => {
    // Limit deterministic jitter to the synchronous close handler, outside ICE and Noise.
    const random = vi.spyOn(Math, 'random').mockReturnValue(0)
    try {
      closed(...args)
    } finally {
      random.mockRestore()
    }
  }
  side.controls[0].close(code, reason)
}

async function loopback(path: Path) {
  const host = new Endpoint('host')
  const client = new Endpoint('client')
  const sides = [host, client]
  const peer = (side: Endpoint) => (side === host ? client : host)
  const connectionId = uuidV7()
  const membershipId = uuidV7()
  const relayEpoch = 7
  const capabilities =
    path === 'p2p'
      ? ['transport.p2p', 'transport.webrtc.resume.v1']
      : ['transport.relay', 'transport.relay.attach', 'transport.relay.resume.v1']
  const failures: unknown[] = []
  const handshakes: unknown[] = []
  const leases = new Map<Endpoint, string>()
  const requests = new Set<string>()
  const routes: Role[] = []
  const resume = Promise.withResolvers<void>()
  let offline = false
  let held = 0

  async function until(condition: () => boolean) {
    await vi.waitUntil(
      () => {
        if (failures.length) {
          throw failures[0]
        }
        return condition()
      },
      { interval: 5, timeout: 5000 }
    )
  }

  async function listen(
    route: string,
    receive: (side: Endpoint, socket: WebSocket, frame: Frame) => void
  ) {
    const server = new WebSocketServer({
      host: '127.0.0.1',
      port: 0,
      path: route,
      verifyClient: (_info, done) => {
        if (offline && route === '/ws/v1/connect') {
          held++
          void resume.promise.then(() => done(true))
        } else {
          done(true)
        }
      }
    })
    onTestFinished(() => {
      resume.resolve()
      for (const socket of server.clients) {
        socket.terminate()
      }
      server.close()
    })
    server.on('connection', (socket) => {
      let side: Endpoint | undefined
      socket.on('error', (error) => failures.push(error))
      socket.on('message', (bytes, binary) => {
        try {
          expect(binary).toBe(false)
          const frame = decodeFrame(bytes.toString(), initialLimits)
          if (!side) {
            expect(frame.type).toBe(route === '/ws' ? 'relay.attach' : 'hello')
            side = sides.find((item) => item.identity.deviceId === frame.payload.deviceId)
            if (!side) {
              throw new Error('Unknown device')
            }
          }
          if (frame.type === 'ping') {
            send(socket, 'pong', { nonce: frame.payload.nonce })
          } else {
            receive(side, socket, frame)
          }
        } catch (error) {
          failures.push(error)
        }
      })
    })
    await once(server, 'listening')
    return address(server)
  }

  function relay(side: Endpoint, socket: WebSocket, { type, payload }: Frame) {
    const other = peer(side)
    if (type === 'relay.attach') {
      expect(payload).toEqual({
        connectionId,
        deviceId: side.identity.deviceId,
        peerDeviceId: other.identity.deviceId,
        ticket: side.attachTicket
      })
      side.data.push(socket)
      send(socket, 'relay.ready', { connectionId, epoch: relayEpoch })
      return
    }
    expect(type).toBe('relay')
    expect(payload).toMatchObject({ connectionId, targetDeviceId: other.identity.deviceId })
    expect(typeof payload.ciphertext).toBe('string')
    if (typeof payload.counter !== 'number') {
      throw new Error('Missing relay counter')
    }
    side.counters.push(payload.counter)
    send(other.data[0], type, payload)
  }

  const relayEndpoint = path === 'relay' ? `ws://${await listen('/ws', relay)}/ws` : undefined
  function assignment(side: Endpoint) {
    return path === 'p2p'
      ? { recoveryTicket: side.ticket }
      : {
          relayEndpoint,
          relayNodeId: 'loopback',
          relayEpoch,
          relayTicket: side.attachTicket,
          relayRecoveryTicket: side.ticket
        }
  }

  function control(side: Endpoint, socket: WebSocket, { type, payload }: Frame) {
    if (type === 'hello') {
      expect(payload).toMatchObject({
        role: side.role,
        accessToken: side.tokens.accessToken,
        protocols: [1],
        capabilities: expect.arrayContaining(capabilities)
      })
      expect(payload.recoveryTickets).toEqual(side.controls.length ? [side.ticket] : undefined)
      side.controls.push(socket)
      send(socket, 'hello.ack', {
        protocol: 1,
        serverVersion: '1.0.0',
        connectionSessionId: uuidV7(),
        heartbeatIntervalMs: 25000,
        ...initialLimits,
        capabilities,
        webrtcEnabled: path === 'p2p'
      })
      return
    }
    if (type === 'connect.request') {
      expect(side.role).toBe('client')
      expect(handshakes).toEqual([])
      expect(payload).toMatchObject({
        hostDeviceId: host.identity.deviceId,
        preferredTransports: [path]
      })
      send(host.controls[0], 'connect.incoming', {
        connectionId,
        authorization: 'account',
        clientDeviceId: client.identity.deviceId,
        clientIdentityKey: client.identity.identityKey,
        preferredTransports: [path],
        ...assignment(host)
      })
      return
    }
    if (type === 'pong') {
      expect(payload.nonce).toBe(`confirmed-${side.controls.length}`)
      side.confirmed++
      return
    }
    expect(payload.connectionId).toBe(connectionId)
    if (type === 'connect.accepted') {
      expect(side.role).toBe('host')
      send(client.controls[0], type, { connectionId, ...assignment(client) })
    } else if (type === 'connection.lease.request') {
      expect(payload.ticket).toBe(side.ticket)
      if (typeof payload.requestId !== 'string' || !payload.requestId) {
        throw new Error('Missing lease request ID')
      }
      expect(requests.has(payload.requestId)).toBe(false)
      requests.add(payload.requestId)
      leases.set(side, payload.requestId)
      if (leases.size === 2) {
        for (const [endpoint, requestId] of leases) {
          const current = endpoint.controls.at(-1)
          if (!current) {
            throw new Error('Missing lease control socket')
          }
          endpoint.ticket = uuidV7()
          send(current, 'connection.lease.ack', {
            connectionId,
            requestId,
            ticket: endpoint.ticket,
            leaseMs: 300000
          })
          // The pong proves the endpoint processed the preceding ack before the outage.
          send(current, 'ping', { nonce: `confirmed-${endpoint.controls.length}` })
        }
        leases.clear()
      }
    } else if (type !== 'connection.lease.close') {
      expect([
        'secure.handshake',
        'transport.selected',
        'signal.offer',
        'signal.answer',
        'signal.ice'
      ]).toContain(type)
      expect(payload.targetDeviceId).toBe(peer(side).identity.deviceId)
      if (type === 'secure.handshake') {
        handshakes.push(payload.step)
      }
      send(peer(side).controls[0], type, payload)
    }
  }

  const gateway = await listen('/ws/v1/connect', control)
  const deviceWsUrl = `wss://${gateway}/ws/v1/connect`
  const api = createServer((req, res) => {
    const side = sides.find(
      (item) => req.headers.authorization === `Bearer ${item.tokens.accessToken}`
    )
    if (!side || req.method !== 'GET') {
      res.writeHead(401).end()
      return
    }
    res.setHeader('Content-Type', 'application/json')
    const route = side === host ? 'host' : `hosts/${host.identity.deviceId}`
    const other = peer(side)
    if (req.url === `/api/v1/routing/${route}`) {
      routes.push(side.role)
      res.end(JSON.stringify({ lane: 'standard', apiBaseUrl: `https://${gateway}`, deviceWsUrl }))
    } else if (req.url === `/api/v1/devices/${other.identity.deviceId}`) {
      res.end(JSON.stringify({ ...descriptor(other.identity, other.role), membershipId }))
    } else {
      res.writeHead(404).end()
    }
  })
  api.listen(0, '127.0.0.1')
  onTestFinished(() => {
    api.close()
    api.closeAllConnections()
  })
  await once(api, 'listening')
  const fetches = vi.spyOn(globalThis, 'fetch')
  onTestFinished(() => fetches.mockRestore())
  const rtc = vi.fn<RemoteRtcFactory>((options) =>
    attachWeriftPeer(
      options,
      new RTCPeerConnection({
        ...rtcConfiguration(options),
        iceUseIpv4: false,
        iceUseIpv6: false,
        iceInterfaceAddresses: { udp4: '127.0.0.1' },
        iceAdditionalHostAddresses: ['127.0.0.1']
      })
    )
  )
  for (const side of sides) {
    const dispose = openRemoteControl({
      role: side.role,
      binding: {
        server: `http://${address(api)}`,
        local: side.identity,
        peer: peer(side).identity,
        tokens: side.tokens
      },
      socket(url) {
        if (url === relayEndpoint) {
          return new DesktopControlSocket(url)
        }
        // The route must be a valid cross-origin WSS pair. Only the local listener omits TLS.
        if (url !== deviceWsUrl) {
          throw new Error('Unexpected gateway route')
        }
        const socket = new DesktopControlSocket(url.replace('wss:', 'ws:'))
        side.sockets.push(socket)
        return socket
      },
      rtc,
      saveTokens: side.saveTokens,
      onReady: side.ready,
      onClose: side.ended,
      onLink(link) {
        side.links.push(link)
        link.onData = (bytes) => side.received.push(new TextDecoder().decode(bytes))
        link.onClose = side.disconnected
      }
    })
    onTestFinished(dispose)
    await until(() => side.ready.mock.calls.length > 0)
  }

  async function exchange(stage: string) {
    const count = host.received.length + 1
    for (const side of sides) {
      side.links[0].send(new TextEncoder().encode(`${side.role}-${stage}`))
    }
    await until(() => sides.every((side) => side.received.length >= count))
    for (const side of sides) {
      expect(side.received).toHaveLength(count)
      expect(side.received.at(-1)).toBe(`${peer(side).role}-${stage}`)
    }
  }

  await until(() => sides.every((side) => side.confirmed === 1))
  await exchange('before')
  return {
    async recover(code: number, reason: string) {
      offline = true
      for (const side of sides) {
        interrupt(side, code, reason)
      }
      await until(() => held === 2)
      await exchange('offline')
      offline = false
      resume.resolve()
      await until(() => sides.every((side) => side.confirmed === 2))
      await exchange('recovered')
      expect(routes).toEqual(['host', 'client'])
      expect(fetches.mock.calls.some(([url]) => String(url).includes('/turn/'))).toBe(false)
      expect(rtc).toHaveBeenCalledTimes(path === 'p2p' ? 2 : 0)
      for (const [options] of rtc.mock.calls) {
        expect(options).toMatchObject({ mode: 'p2p', iceServers: [] })
      }
      expect(handshakes).toEqual([1, 2])
      for (const side of sides) {
        expect(side.saveTokens).not.toHaveBeenCalled()
        expect(side.controls).toHaveLength(2)
        expect(side.data).toHaveLength(path === 'relay' ? 1 : 0)
        expect(side.counters).toEqual(path === 'relay' ? [0, 1, 2] : [])
        expect(side.links).toHaveLength(1)
        expect(side.links[0].path).toBe(path)
        expect(side.ended).not.toHaveBeenCalled()
        expect(side.disconnected).not.toHaveBeenCalled()
      }
    },
    expire() {
      const clock = vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 300_000)
      try {
        for (const side of sides) {
          expect(() => side.links[0].send(Uint8Array.of(1))).toThrow()
          expect(side.disconnected).toHaveBeenCalledOnce()
        }
      } finally {
        clock.mockRestore()
      }
    },
    async terminate(code: number, reason: string) {
      client.controls[1].close(code, reason)
      await until(() => client.disconnected.mock.calls.length > 0)
      expect(client.disconnected).toHaveBeenCalledOnce()
      expect(client.ended).toHaveBeenCalledOnce()
      expect(() => client.links[0].send(Uint8Array.of(1))).toThrow()
    }
  }
}

describe.each(['p2p', 'relay'] as const)('%s control recovery', (path) => {
  it.each([
    { code: 4001, reason: 'server shutdown', terminal: 4003, final: 'CONNECTION_REPLACED' },
    { code: 4009, reason: 'server shutdown', terminal: 4004, final: 'DEVICE_REVOKED' },
    { code: 1013, reason: 'temporary', terminal: 1013, final: 'rediscover gateway' },
    { code: 1013, reason: 'server shutdown', terminal: 0, final: 'expiry' },
    { code: 4009, reason: 'heartbeat timeout', terminal: 0, final: 'expiry' },
    { code: 1001, reason: 'going away', terminal: 0, final: 'expiry' }
  ])(
    'keeps one authenticated link across $code $reason and closes it on $terminal $final',
    async ({ code, reason, terminal, final }) => {
      const session = await loopback(path)
      await session.recover(code, reason)
      if (terminal) {
        await session.terminate(terminal, final)
      } else {
        session.expire()
      }
    },
    15000
  )
})
