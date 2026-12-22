import { afterEach, expect, it, vi } from 'vitest'
import {
  decodeFrame,
  encodeFrame,
  initialLimits,
  type Payload
} from '../../../../src/shared/remote-runtime/remote-link/control-protocol'
import { createNoise } from '../../../../src/shared/remote-runtime/remote-link/noise'
import {
  decodeBase64Url,
  encodeBase64Url,
  uuidV7
} from '../../../../src/shared/remote-runtime/remote-link/pairing-encoding'
import { newIdentity } from '../../../../src/shared/remote-runtime/remote-link/pairing-wire'
import { closeRemoteClient, openRemoteStream } from './client'

vi.mock('./rtc', () => ({
  createRemoteRtc: () => {
    throw new Error('Unexpected RTC')
  }
}))

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

const recoveryScenarios = [
  'resume',
  'expiry',
  'unconfirmed',
  'peer close',
  'legacy',
  'repeated access expiry'
] as const

it.each(recoveryScenarios)(
  'handles mobile RPC stream recovery and relay traffic on %s',
  async (scenario) => {
    vi.useFakeTimers()
    vi.spyOn(Math, 'random').mockReturnValue(0.5)
    const local = newIdentity()
    const peer = newIdentity()
    const binding = {
      local,
      peer,
      server: 'https://account.example.test',
      tokens: {
        accessToken: uuidV7(),
        refreshToken: uuidV7(),
        accessTokenExpiresAt: Date.now() + 3600000,
        refreshTokenExpiresAt: Date.now() + 7200000
      }
    }
    const connectionId = uuidV7()
    const ticket = uuidV7()
    const relayTicket = uuidV7()
    const rotated = uuidV7()
    const host = createNoise({ ...binding, local: peer, peer: local }, 'host', connectionId)
    const gateway = 'wss://gateway.example.test/ws/v1/connect'
    const relay = 'wss://node.example.test/ws'
    const controls: Socket[] = []
    const nodes: Socket[] = []
    const hellos: Payload[] = []
    const requests: Payload[] = []
    const packets: number[] = []
    const messages: string[] = []
    const attach: Payload[] = []
    const save = vi.fn()
    const fetcher = vi.fn(async (url: string) =>
      url.includes('/routing/hosts/')
        ? Response.json({
            lane: 'pro',
            apiBaseUrl: 'https://gateway.example.test',
            deviceWsUrl: gateway
          })
        : Response.json({
            role: 'host',
            deviceId: peer.deviceId,
            identityKey: peer.identityKey,
            membershipId: uuidV7()
          })
    )
    vi.stubGlobal('fetch', fetcher)
    class Socket {
      static OPEN = 1
      readyState = 1
      bufferedAmount = 0
      onopen?: () => void
      onmessage?: (event: { data: string }) => void
      onclose?: (event: { code: number; reason: string }) => void
      close = vi.fn()
      readonly url: string
      constructor(url: string) {
        this.url = url
        if (url === gateway) {
          controls.push(this)
        } else if (url === relay) {
          nodes.push(this)
        } else {
          throw new Error('Unexpected destination')
        }
        queueMicrotask(() => this.onopen?.())
      }
      respond(type: string, payload: Payload) {
        this.onmessage?.({ data: encodeFrame(type, payload, initialLimits) })
      }
      send(text: string) {
        const { type, payload } = decodeFrame(text, initialLimits)
        if (this.url === gateway && text.includes(relayTicket)) {
          throw new Error('Leaked attach ticket')
        }
        if (type === 'hello') {
          hellos.push(payload)
          this.respond('hello.ack', {
            protocol: 1,
            serverVersion: '1',
            connectionSessionId: uuidV7(),
            heartbeatIntervalMs: 25000,
            ...initialLimits,
            capabilities:
              scenario === 'legacy'
                ? ['transport.relay']
                : ['transport.relay', 'transport.relay.attach', 'transport.relay.resume.v1']
          })
        } else if (type === 'connect.request') {
          this.respond('connect.accepted', {
            connectionId,
            relayEndpoint: relay,
            relayTicket,
            relayNodeId: 'node',
            relayEpoch: 7,
            relayRecoveryTicket: ticket
          })
        } else if (type === 'relay.attach' && this.url === relay) {
          attach.push(payload)
          this.respond('relay.ready', { connectionId, epoch: 7 })
        } else if (type === 'secure.handshake' && typeof payload.data === 'string') {
          host.read(decodeBase64Url(payload.data))
          this.respond(type, {
            connectionId,
            targetDeviceId: local.deviceId,
            step: 2,
            data: encodeBase64Url(host.write())
          })
        } else if (type === 'connection.lease.request') {
          requests.push(payload)
          if (scenario !== 'unconfirmed') {
            this.respond('connection.lease.ack', { ...payload, ticket: rotated, leaseMs: 300000 })
          }
        } else if (
          type === 'relay' &&
          typeof payload.ciphertext === 'string' &&
          typeof payload.counter === 'number'
        ) {
          const bytes = host.decrypt(decodeBase64Url(payload.ciphertext))
          packets.push(payload.counter)
          if (bytes[0] === 3) {
            messages.push(new TextDecoder().decode(bytes.subarray(9)))
          }
        }
      }
    }
    vi.stubGlobal('WebSocket', Socket)
    try {
      if (scenario === 'repeated access expiry') {
        const pair = { ...binding.tokens, accessToken: uuidV7(), refreshToken: uuidV7() }
        const expired = () =>
          Response.json(
            {
              error: {
                code: 'TOKEN_EXPIRED',
                message: 'Expired',
                requestId: uuidV7(),
                retryable: false
              }
            },
            { status: 401 }
          )
        fetcher
          .mockResolvedValueOnce(expired())
          .mockResolvedValueOnce(Response.json(pair))
          .mockResolvedValueOnce(expired())
        save.mockImplementationOnce(async (tokens: typeof binding.tokens) => {
          binding.tokens = tokens
        })
        await expect(
          openRemoteStream(binding, save, vi.fn(), new AbortController().signal)
        ).rejects.toThrow('CONNECTION_FAILED')
        const routing = `${binding.server}/api/v1/routing/hosts/${peer.deviceId}`
        expect(fetcher.mock.calls.map(([url]) => url)).toEqual([
          routing,
          `${binding.server}/api/v1/auth/refresh`,
          routing
        ])
        expect(save).toHaveBeenCalledExactlyOnceWith(pair)
        expect(controls).toHaveLength(0)
      }
      const opening = openRemoteStream(binding, save, vi.fn(), new AbortController().signal)
      await vi.advanceTimersByTimeAsync(0)
      const stream = await opening
      const closed = vi.fn()
      stream.onClose = closed
      stream.send('before')
      if (scenario === 'repeated access expiry') {
        expect(hellos[0].accessToken).toBe(binding.tokens.accessToken)
        expect(messages).toEqual(['before'])
        expect(save).toHaveBeenCalledOnce()
        return
      }
      if (scenario === 'legacy') {
        expect(nodes).toHaveLength(0)
        expect(requests).toHaveLength(0)
      } else {
        expect(attach).toEqual([
          {
            connectionId,
            deviceId: local.deviceId,
            peerDeviceId: peer.deviceId,
            ticket: relayTicket
          }
        ])
        expect(requests[0]).toMatchObject({ connectionId, ticket })
      }
      if (scenario === 'peer close') {
        controls[0].respond('connection.lease.close', { connectionId })
      } else {
        controls[0].onclose?.({ code: 4009, reason: 'heartbeat timeout' })
      }
      if (scenario === 'resume') {
        stream.send('offline')
        await vi.advanceTimersByTimeAsync(7500)
        expect(hellos[1].recoveryTickets).toEqual([rotated])
        expect(requests[1].ticket).toBe(rotated)
        expect(requests[1].requestId).not.toBe(requests[0].requestId)
        controls[0].onclose?.({ code: 4004, reason: 'DEVICE_REVOKED' })
        stream.send('after')
        expect(messages).toEqual(['before', 'offline', 'after'])
        expect(packets).toEqual([0, 1, 2, 3])
        expect(closed).not.toHaveBeenCalled()
        expect(nodes).toHaveLength(1)
        expect(nodes[0].close).not.toHaveBeenCalled()
        expect(fetcher).toHaveBeenCalledTimes(2)
      } else {
        if (scenario === 'expiry') {
          vi.setSystemTime(Date.now() + 300000)
          expect(() => stream.send('expired')).toThrow()
        }
        expect(closed).toHaveBeenCalledOnce()
        if (scenario !== 'legacy') {
          expect(nodes[0].close).toHaveBeenCalledOnce()
        }
        expect(messages).toEqual(['before'])
      }
      expect(save).not.toHaveBeenCalled()
    } finally {
      closeRemoteClient(local.deviceId)
    }
  }
)
