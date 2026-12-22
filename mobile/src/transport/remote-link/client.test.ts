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
import { dialRemote } from './dial'
import { connect } from '../rpc/direct-rpc-connect'
import { FakeSession } from '../connection/mobile-endpoint-supervisor-test-fakes'

vi.mock('../rpc/direct-rpc-connect', () => ({ connect: vi.fn() }))

vi.mock('./rtc', () => ({
  createRemoteRtc: () => ({ receive: vi.fn(), send: vi.fn(), close: vi.fn() })
}))

afterEach(() => {
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

it('completes an encrypted relay dial after slow admission, slow ICE and a stalled RTC peer', async () => {
  vi.useFakeTimers()
  const local = newIdentity()
  const peer = newIdentity()
  const binding = {
    server: 'http://127.0.0.1:3000',
    local,
    peer,
    tokens: {
      accessToken: uuidV7(),
      accessTokenExpiresAt: Date.now() + 3_600_000,
      refreshToken: uuidV7(),
      refreshTokenExpiresAt: Date.now() + 86_400_000
    }
  }
  const connectionId = uuidV7()
  const host = createNoise({ ...binding, local: peer, peer: local }, 'host', connectionId)
  const selections: { transport: unknown; elapsed: number }[] = []
  vi.stubGlobal('fetch', async (url: string) => {
    if (url.includes('/routing/')) {
      return new Response(null, { status: 404 })
    }
    if (url.includes('/turn/credentials')) {
      const { promise, resolve } = Promise.withResolvers<void>()
      setTimeout(resolve, 4_000)
      await promise
      return new Response(JSON.stringify({ iceServers: [] }))
    }
    return new Response(
      JSON.stringify({
        role: 'host',
        deviceId: peer.deviceId,
        identityKey: peer.identityKey,
        membershipId: uuidV7()
      })
    )
  })
  const socketClosed = vi.fn()
  class ControlSocket {
    static OPEN = 1
    readyState = 1
    bufferedAmount = 0
    onopen?: () => void
    onmessage?: (event: { data: string }) => void

    constructor() {
      queueMicrotask(() => this.onopen?.())
    }

    respond(type: string, payload: Payload) {
      this.onmessage?.({ data: encodeFrame(type, payload, initialLimits) })
    }

    send(text: string) {
      const { type, payload } = decodeFrame(text, initialLimits)
      if (type === 'hello') {
        this.respond('hello.ack', {
          protocol: 1,
          serverVersion: '1.0.0',
          connectionSessionId: uuidV7(),
          heartbeatIntervalMs: 75_000,
          ...initialLimits,
          capabilities: ['transport.p2p', 'transport.turn', 'transport.relay'],
          webrtcFallbackTimeoutMs: 65_000
        })
      } else if (type === 'connect.request') {
        setTimeout(() => this.respond('connect.accepted', { connectionId }), 12_000)
      } else if (type === 'transport.selected') {
        selections.push({ transport: payload.transport, elapsed: Date.now() - started })
      } else if (type === 'secure.handshake' && typeof payload.data === 'string') {
        host.read(decodeBase64Url(payload.data))
        setTimeout(
          () =>
            this.respond('secure.handshake', {
              connectionId,
              targetDeviceId: local.deviceId,
              step: 2,
              data: encodeBase64Url(host.write())
            }),
          9_999
        )
      }
    }

    close = socketClosed
  }
  vi.stubGlobal('WebSocket', ControlSocket)
  const onPath = vi.fn()
  const started = Date.now()
  const dial = openRemoteStream(binding, vi.fn(), onPath, new AbortController().signal)
  try {
    const [stream] = await Promise.all([dial, vi.advanceTimersByTimeAsync(65_000)])
    // The 12s admission delay is outside the 6s ICE budget, which includes the 4s credentials fetch.
    expect(selections).toEqual([{ transport: 'relay', elapsed: 18_000 }])
    expect(onPath).toHaveBeenCalledExactlyOnceWith('relay')
    // A second RPC consumer can be replaced during migration while the original still has subscribers.
    const cancelled = new AbortController()
    const second = new FakeSession('connected')
    second.close.mockImplementation(() => cancelled.abort())
    vi.mocked(connect).mockReturnValue(second)
    const candidate = dialRemote({
      host: { endpoint: 'ws://localhost', deviceToken: 'local', publicKeyB64: 'key' },
      binding,
      saveTokens: vi.fn(),
      options: {},
      onLog: vi.fn(),
      onTerminal: vi.fn()
    })
    const opts = vi.mocked(connect).mock.calls[0]?.[3]
    if (!opts || typeof opts === 'function' || !opts.openStream) {
      throw new Error('Expected a stream transport')
    }
    await opts.openStream(cancelled.signal)
    const closed = vi.fn()
    stream.onClose = closed
    candidate.close()
    await vi.advanceTimersByTimeAsync(0)
    expect(closed).not.toHaveBeenCalled()
    stream.send('still connected')
    stream.close()
    // Reopening in the same turn must cancel the pending teardown of the last stream.
    const replacement = await openRemoteStream(
      binding,
      vi.fn(),
      onPath,
      new AbortController().signal
    )
    expect(socketClosed).not.toHaveBeenCalled()
    replacement.send('replacement')
    replacement.close()
    await vi.advanceTimersByTimeAsync(0)
    expect(socketClosed).toHaveBeenCalledTimes(1)
  } finally {
    closeRemoteClient(local.deviceId)
  }
})
