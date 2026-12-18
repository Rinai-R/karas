import { expect, it, vi } from 'vitest'
import { RTCPeerConnection } from 'werift'
import type { RemoteSignal } from '../../shared/remote-runtime/remote-link/contract'
import { attachWeriftPeer, createRemoteRtc } from './rtc'

function loopbackPeer(): RTCPeerConnection {
  return new RTCPeerConnection({
    iceServers: [],
    iceUseIpv4: false,
    iceUseIpv6: false,
    iceInterfaceAddresses: { udp4: '127.0.0.1' },
    iceAdditionalHostAddresses: ['127.0.0.1']
  })
}

it('exchanges ordered binary packets on an actual loopback DataChannel with trickled ICE', async () => {
  const clientPeer = loopbackPeer()
  const hostPeer = loopbackPeer()
  const outbound: RemoteSignal[] = []
  const inbound: RemoteSignal[] = []
  const received: Uint8Array[] = []
  const packets = [
    Uint8Array.of(255, 1, 0, 2, 254).subarray(1, 4),
    new Uint8Array(12 * 1024).fill(211),
    Uint8Array.of(255, 254)
  ]
  const echoed = Promise.withResolvers<void>()
  const failed = vi.fn(() => echoed.reject(new Error('Unexpected RTC closure')))
  const hostOpen = vi.fn()
  const host = attachWeriftPeer(
    {
      mode: 'p2p',
      role: 'host',
      iceServers: [],
      signal(frame) {
        inbound.push(frame)
        client.receive(frame)
      },
      onOpen: hostOpen,
      onData(bytes) {
        host.send(bytes)
      },
      onClose: failed
    },
    hostPeer
  )
  const client = attachWeriftPeer(
    {
      mode: 'p2p',
      role: 'client',
      iceServers: [],
      signal(frame) {
        outbound.push(frame)
        // Deliver the offer last to exercise early remote ICE buffering.
        if (frame.type === 'signal.ice') {
          host.receive(frame)
          host.receive(outbound[0])
        }
      },
      onOpen() {
        for (const packet of packets) {
          client.send(packet)
        }
      },
      onData(bytes) {
        received.push(bytes)
        if (received.length === packets.length) {
          echoed.resolve()
        }
      },
      onClose: failed
    },
    clientPeer
  )
  try {
    await echoed.promise
    expect(hostOpen).toHaveBeenCalledTimes(1)
    expect(outbound.map((frame) => frame.type)).toEqual(['signal.offer', 'signal.ice'])
    expect(inbound.map((frame) => frame.type)).toEqual(['signal.answer', 'signal.ice'])
    for (const frames of [outbound, inbound]) {
      expect(frames[0].payload.sdp).not.toContain('a=candidate:')
      expect(frames[1].payload.candidate).toMatchObject({
        candidate: expect.stringContaining('127.0.0.1'),
        sdpMLineIndex: 0
      })
    }
    expect(received.map((data) => [...data])).toEqual(packets.map((data) => [...data]))
  } finally {
    host.close()
    client.close()
  }
  expect(failed).not.toHaveBeenCalled()
})

it('rejects a relay-only attempt without usable TURN credentials before exposing host ICE', async () => {
  const closed = Promise.withResolvers<void>()
  const signal = vi.fn()
  const onClose = vi.fn(closed.resolve)
  const rtc = createRemoteRtc({
    mode: 'turn',
    role: 'client',
    iceServers: [],
    signal,
    onOpen: vi.fn(),
    onData: vi.fn(),
    onClose
  })
  try {
    await closed.promise
    expect(signal).not.toHaveBeenCalled()
  } finally {
    rtc.close()
  }
  expect(onClose).toHaveBeenCalledTimes(1)
})

it('disposes a superseded offer before the asynchronous dial can signal', async () => {
  const peer = loopbackPeer()
  const signal = vi.fn()
  const onClose = vi.fn()
  const rtc = attachWeriftPeer(
    {
      mode: 'p2p',
      role: 'client',
      iceServers: [],
      signal,
      onOpen: vi.fn(),
      onData: vi.fn(),
      onClose
    },
    peer
  )
  rtc.close()
  await Promise.resolve()
  expect(peer.signalingState).toBe('closed')
  expect(signal).not.toHaveBeenCalled()
  expect(onClose).not.toHaveBeenCalled()
})
