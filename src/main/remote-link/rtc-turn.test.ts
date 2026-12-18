import { createSocket, type RemoteInfo } from 'node:dgram'
import { once } from 'node:events'
import { expect, it, vi } from 'vitest'
import { classes, Message, methods, parseMessage, RTCPeerConnection } from 'werift'
import { attachWeriftPeer } from './rtc'

const loopback = '127.0.0.1'

function udpHandles(): number {
  return process.getActiveResourcesInfo().filter((resource) => resource === 'UDPWrap').length
}

it.each(['rejected', 'silent', 'late success'])(
  'releases UDP sockets across repeated %s TURN allocations',
  async (scenario) => {
    const server = createSocket('udp4')
    server.bind(0, loopback)
    await once(server, 'listening')
    const baseline = udpHandles()
    const iceServers = [
      { urls: [`turn:${loopback}:${server.address().port}`], username: 'user', credential: 'test' }
    ]
    try {
      for (let attempt = 0; attempt < 3; attempt++) {
        const peer = new RTCPeerConnection({
          iceServers,
          iceTransportPolicy: 'relay',
          iceInterfaceAddresses: { udp4: loopback },
          iceUseIpv4: false,
          iceUseIpv6: false
        })
        const allocation = Promise.withResolvers<{ data: Buffer; from: RemoteInfo }>()
        server.once('message', (data, from) => allocation.resolve({ data, from }))
        const rtc = attachWeriftPeer(
          {
            mode: 'turn',
            role: 'client',
            iceServers,
            signal: vi.fn(),
            onOpen: vi.fn(),
            onClose: vi.fn(),
            onData: vi.fn()
          },
          peer
        )
        try {
          const { data, from } = await allocation.promise
          const request = parseMessage(data)
          if (request?.messageMethod !== methods.ALLOCATE) {
            throw new Error('Expected a TURN allocation request')
          }
          expect(udpHandles()).toBe(baseline + 1)
          if (scenario === 'rejected') {
            const response = new Message(
              methods.ALLOCATE,
              classes.ERROR,
              request.transactionId
            ).setAttribute('ERROR-CODE', [403, 'Forbidden'])
            server.send(response.bytes, from.port, from.address)
            await expect.poll(() => peer.iceGatheringState).toBe('complete')
          } else {
            rtc.close()
            if (scenario === 'late success') {
              const response = new Message(
                methods.ALLOCATE,
                classes.RESPONSE,
                request.transactionId
              )
                .setAttribute('XOR-RELAYED-ADDRESS', [loopback, 50000])
                .setAttribute('XOR-MAPPED-ADDRESS', [from.address, from.port])
                .setAttribute('LIFETIME', 600)
              server.send(response.bytes, from.port, from.address)
            }
          }
          await expect.poll(udpHandles).toBe(baseline)
        } finally {
          rtc.close()
        }
      }
    } finally {
      server.close()
      await once(server, 'close')
    }
    await expect.poll(udpHandles).toBe(baseline - 1)
  }
)
