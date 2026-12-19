import { createSocket } from 'node:dgram'
import { once } from 'node:events'
import { afterEach, expect, it, vi } from 'vitest'
import {
  classes,
  createTurnClient,
  makeIntegrityKey,
  Message,
  methods,
  parseMessage,
  RTCPeerConnection,
  type Address
} from 'werift'
import { attachWeriftPeer } from './rtc'

const loopback = '127.0.0.1'
const peer: Address = [loopback, 51000]
const key = makeIntegrityKey('user', 'test-realm', 'test')

function reject(request: Message, code: number): Message {
  return new Message(request.messageMethod, classes.ERROR, request.transactionId)
    .setAttribute('ERROR-CODE', [code, 'private error text'])
    .setAttribute('REALM', 'test-realm')
    .setAttribute('NONCE', Buffer.from(`nonce-${code}`))
}

function success(request: Message): Message {
  return new Message(request.messageMethod, classes.RESPONSE, request.transactionId)
}

async function serve(reply: (request: Message) => Message, lifetime = 600) {
  const server = createSocket('udp4')
  server.bind(0, loopback)
  await once(server, 'listening')
  const requests: Message[] = []
  server.on('message', (data, from) => {
    // Only the first Allocate is unsigned. Verify subsequent datagrams on the wire.
    const request = parseMessage(data)
    if (request?.messageClass === classes.INDICATION) {
      return
    }
    if (request?.messageMethod === methods.ALLOCATE && !request.getAttributeValue('NONCE')) {
      server.send(reject(request, 401).bytes, from.port, from.address)
      return
    }
    const signed = parseMessage(data, key)
    if (!signed) {
      const invalid = new Message(methods.CHANNEL_BIND, classes.REQUEST, data.subarray(8, 20))
      server.send(reject(invalid, 403).addMessageIntegrity(key).bytes, from.port, from.address)
      return
    }
    requests.push(signed)
    const response =
      signed.messageMethod === methods.ALLOCATE
        ? success(signed)
            .setAttribute('XOR-RELAYED-ADDRESS', [loopback, 50000])
            .setAttribute('XOR-MAPPED-ADDRESS', [from.address, from.port])
            .setAttribute('LIFETIME', lifetime)
        : reply(signed)
    server.send(response.addMessageIntegrity(key).addFingerprint().bytes, from.port, from.address)
  })
  const port = server.address().port
  return {
    requests,
    port,
    connect: () =>
      createTurnClient(
        { address: [loopback, port], username: 'user', password: 'test' },
        { interfaceAddresses: { udp4: loopback } }
      ),
    async close() {
      server.close()
      await once(server, 'close')
    }
  }
}

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

it('renews the same channel before its five-minute peer permission lapses', async () => {
  const server = await serve(success)
  const turn = await server.connect()
  try {
    const first = await turn.getChannel(peer)
    vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 270_000)
    await Promise.all([turn.getChannel(peer), turn.getChannel(peer)])
    expect(server.requests.slice(1).map((r) => r.getAttributeValue('CHANNEL-NUMBER'))).toEqual([
      first.number,
      first.number
    ])
  } finally {
    await turn.close()
    await server.close()
  }
})

it('renews fallback permissions once per peer IP and retries a rejected renewal', async () => {
  let attempts = 0
  const server = await serve((request) =>
    ++attempts === 2 ? reject(request, 500) : success(request)
  )
  const turn = await server.connect()
  try {
    const otherPort: Address = [loopback, 51001]
    await turn.getPermission(peer)
    await turn.getPermission(otherPort)
    expect(attempts).toBe(1)
    vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 270_000)
    await expect(turn.getPermission(peer)).rejects.toThrow()
    await Promise.all([turn.getPermission(peer), turn.getPermission(otherPort)])
    expect(server.requests.slice(1).map((r) => r.messageMethod)).toEqual([
      methods.CREATE_PERMISSION,
      methods.CREATE_PERMISSION,
      methods.CREATE_PERMISSION
    ])
  } finally {
    await turn.close()
    await server.close()
  }
})

it('re-signs the transaction after a stale nonce without the previous integrity and fingerprint', async () => {
  const server = await serve((request) =>
    request.getAttributeValue('NONCE').equals(Buffer.from('nonce-438'))
      ? success(request)
      : reject(request, 438)
  )
  const turn = await server.connect()
  try {
    await turn.getChannel(peer)
    const [first, retry] = server.requests.slice(1)
    expect(retry.transactionIdHex).not.toBe(first.transactionIdHex)
    expect(retry.getAttributeValue('CHANNEL-NUMBER')).toBe(
      first.getAttributeValue('CHANNEL-NUMBER')
    )
  } finally {
    await turn.close()
    await server.close()
  }
})

it('retries a failed allocation refresh within the lease, adopts the new lifetime and stops on deletion', async () => {
  let attempts = 0
  const server = await serve((request) => {
    attempts++
    return attempts === 1
      ? reject(request, 500)
      : success(request).setAttribute('LIFETIME', attempts === 2 ? 60 : 0)
  }, 120)
  const iceServers = [
    { urls: [`turn:${loopback}:${server.port}`], username: 'user', credential: 'test' }
  ]
  const pc = new RTCPeerConnection({
    iceServers,
    iceTransportPolicy: 'relay',
    iceInterfaceAddresses: { udp4: loopback },
    iceUseIpv4: false,
    iceUseIpv6: false
  })
  const events: unknown[] = []
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  const rtc = attachWeriftPeer(
    {
      mode: 'turn',
      role: 'client',
      iceServers,
      signal: vi.fn(),
      onOpen: vi.fn(),
      onClose: vi.fn(),
      onData: vi.fn(),
      diagnose(event) {
        if (event.event === 'turn') {
          events.push(event)
        }
      }
    },
    pc
  )
  try {
    await vi.waitFor(() => expect(pc.iceGatheringState).toBe('complete'))
    expect(events).toEqual([{ event: 'turn', state: 'allocated', lifetimeSeconds: 120 }])
    const started = Date.now()
    for (const state of ['failed', 'refreshed', 'expired']) {
      await vi.advanceTimersToNextTimerAsync()
      await vi.waitFor(() => expect(events.at(-1)).toMatchObject({ state }), { interval: 5 })
      if (state === 'refreshed') {
        expect(Date.now() - started).toBeLessThan(120_000)
      }
    }
    expect(events.slice(1)).toEqual([
      { event: 'turn', state: 'failed' },
      { event: 'turn', state: 'refreshed', lifetimeSeconds: 60 },
      { event: 'turn', state: 'expired' }
    ])
    await vi.advanceTimersByTimeAsync(120_000)
    expect(server.requests.slice(1).map((r) => r.getAttributeValue('LIFETIME'))).toEqual([
      120, 120, 60
    ])
  } finally {
    rtc.close()
    await server.close()
  }
})
