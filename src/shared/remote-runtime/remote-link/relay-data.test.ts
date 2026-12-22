import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { RemoteControlSocket, RemoteOptions } from './contract'
import {
  decodeFrame,
  encodeFrame,
  initialLimits,
  type Frame,
  type Payload
} from './control-protocol'
import { openRelayData, parseRelayAssignment } from './relay-data'

const assignment = {
  relayEndpoint: 'wss://relay.example/ws',
  relayTicket: 'attach-only',
  relayNodeId: 'node',
  relayEpoch: 7
}
const id = 'connection'
const attached = { connectionId: id, epoch: assignment.relayEpoch }
const incoming = { connectionId: id, targetDeviceId: 'local', counter: 0, ciphertext: 'AQ' }
const outgoing = { ...incoming, targetDeviceId: 'peer' }

beforeEach(() => {
  vi.useFakeTimers()
})

afterEach(() => {
  vi.useRealTimers()
})

function connect(limits = initialLimits) {
  const sent: Frame[] = []
  const send = vi.fn((text: string) => {
    sent.push(decodeFrame(text, initialLimits))
  })
  const socket: RemoteControlSocket = {
    onOpen: vi.fn(),
    onClose: vi.fn(),
    onText: vi.fn(),
    send,
    close: vi.fn(() => socket.onClose())
  }
  const dial = vi.fn(() => socket)
  const options: RemoteOptions = {
    role: 'host',
    binding: {
      server: 'https://control.example',
      local: { deviceId: 'local', identityKey: 'public', privateKey: 'private' },
      peer: { deviceId: 'peer', identityKey: 'remote' },
      tokens: {
        accessToken: 'access',
        refreshToken: 'refresh',
        accessTokenExpiresAt: Date.now() + 3600000,
        refreshTokenExpiresAt: Date.now() + 86400000
      }
    },
    socket: dial,
    saveTokens: vi.fn(),
    onLink: vi.fn(),
    onClose: vi.fn()
  }
  const ready = vi.fn()
  const failed = vi.fn()
  const receive = vi.fn()
  const data = openRelayData({ options, id, assignment, limits, ready, failed, receive })
  function push(type: string, payload: Payload) {
    socket.onText(encodeFrame(type, payload, initialLimits))
  }
  function attach() {
    socket.onOpen()
    push('relay.ready', attached)
  }
  return { data, socket, dial, push, attach, send, sent, ready, receive, failed }
}

it('uses control relay for incomplete assignments and keeps recovery credentials separate', () => {
  for (const field of Object.keys(assignment)) {
    expect(parseRelayAssignment({ ...assignment, [field]: undefined })).toBeUndefined()
  }
  const payload = { ...assignment, relayRecoveryTicket: 'resume-only', relayEpoch: 0 }
  expect(parseRelayAssignment(payload)).toEqual({ ...assignment, relayEpoch: 0 })
  for (const host of ['localhost', '127.0.0.1', '[::1]']) {
    const relayEndpoint = `ws://${host}:1234/ws`
    expect(parseRelayAssignment({ ...assignment, relayEndpoint })?.relayEndpoint).toBe(
      relayEndpoint
    )
  }
})

it('fails closed on complete invalid assignments without exposing the ticket or URL', () => {
  for (const relayEndpoint of [
    'https://relay.example/ws',
    'wss://relay.example/ws/v1/connect',
    'ws://localhost.example/ws',
    'ws://192.168.1.10/ws',
    'wss://local@relay.example/ws',
    'wss://relay.example/ws?ticket=secret',
    'wss://relay.example/ws#secret',
    'wss://relay.example:invalid/ws',
    'wss://relay.example\\@localhost/ws',
    'wss:///ws'
  ]) {
    expect(() => parseRelayAssignment({ ...assignment, relayEndpoint })).toThrow(
      /^Invalid relay assignment$/
    )
  }
  for (const invalid of [
    { relayEpoch: -1 },
    { relayEpoch: 0.5 },
    { relayEpoch: Number.MAX_SAFE_INTEGER + 1 },
    { relayNodeId: ' ' },
    { relayTicket: '' },
    { relayTicket: null }
  ]) {
    expect(() => parseRelayAssignment({ ...assignment, ...invalid })).toThrow(
      'Invalid relay assignment'
    )
  }
})

it('binds one attach to the device pair and filters fields on both relay directions', () => {
  const { data, socket, dial, push, sent, ready, receive, failed } = connect()
  expect(dial).toHaveBeenCalledWith(assignment.relayEndpoint)
  expect(data.healthy()).toBe(false)
  socket.onOpen()
  socket.onOpen()
  expect(() => data.send(outgoing)).toThrow()
  expect(sent).toEqual([
    {
      type: 'relay.attach',
      payload: { connectionId: id, deviceId: 'local', peerDeviceId: 'peer', ticket: 'attach-only' }
    }
  ])
  expect(ready).not.toHaveBeenCalled()
  push('relay.ready', { ...attached, nodeId: 'node', deviceId: 'local', peerDeviceId: 'peer' })
  expect(ready).toHaveBeenCalledOnce()
  expect(data.healthy()).toBe(true)
  data.send({ ...outgoing, ticket: 'private' })
  push('ping', { nonce: 'challenge', ticket: 'private' })
  push('relay', { ...incoming, ticket: 'private' })
  expect(sent.slice(1)).toEqual([
    { type: 'relay', payload: outgoing },
    { type: 'pong', payload: { nonce: 'challenge' } }
  ])
  expect(receive.mock.calls).toEqual([[{ type: 'relay', payload: incoming }]])
  data.close()
  expect(failed).not.toHaveBeenCalled()
  expect(data.healthy()).toBe(false)
  expect(() => data.send(outgoing)).toThrow()
})

it.each([
  { connectionId: 'another' },
  { epoch: 8 },
  { epoch: undefined },
  { nodeId: 'another' },
  { deviceId: 'peer' },
  { peerDeviceId: 'local' }
])('rejects a mismatched ready binding %o', (changes) => {
  const { socket, push, ready, failed } = connect()
  socket.onOpen()
  push('relay.ready', { ...attached, ...changes })
  push('relay.ready', attached)
  expect(failed).toHaveBeenCalledOnce()
  expect(ready).not.toHaveBeenCalled()
})

it('rejects premature ready and data before the attach is confirmed', () => {
  const unopened = connect()
  unopened.push('relay.ready', attached)
  unopened.socket.onOpen()
  expect(unopened.failed).toHaveBeenCalledOnce()
  expect(unopened.sent).toEqual([])
  const opening = connect()
  opening.socket.onOpen()
  opening.push('relay', incoming)
  expect(opening.failed).toHaveBeenCalledOnce()
  expect(opening.receive).not.toHaveBeenCalled()
})

const invalidFrames: [string, Payload][] = [
  ['relay.detach', { connectionId: id }],
  ['relay.ready', attached],
  ['secure.handshake', { connectionId: id, targetDeviceId: 'local', step: 1, data: 'AQ' }],
  ['ping', { nonce: '' }],
  ['ping', { connectionId: 'another', nonce: 'challenge' }],
  ['relay', outgoing],
  ['relay', { ...incoming, connectionId: 'another' }],
  ['relay', { ...incoming, epoch: 8 }],
  ['relay', { ...incoming, counter: -1 }],
  ['relay', { ...incoming, counter: Number.MAX_SAFE_INTEGER + 1 }],
  ['relay', { ...incoming, ciphertext: 'AR' }],
  ['relay', { ...incoming, ciphertext: 'AQ==' }]
]

it.each(invalidFrames)('terminates on unexpected or invalid %s %o', (type, payload) => {
  const { data, socket, attach, push, receive, failed } = connect()
  attach()
  push(type, payload)
  push('relay', incoming)
  socket.onClose()
  expect(failed).toHaveBeenCalledOnce()
  expect(socket.close).toHaveBeenCalledOnce()
  expect(receive).not.toHaveBeenCalled()
  expect(data.healthy()).toBe(false)
})

it('keeps late events from a closed data socket out of its replacement', () => {
  const previous = connect()
  previous.attach()
  previous.socket.onClose(1006)
  const current = connect()
  current.attach()
  previous.push('relay', incoming)
  previous.socket.onClose()
  current.push('relay', incoming)
  expect(previous.failed).toHaveBeenCalledOnce()
  expect(previous.receive).not.toHaveBeenCalled()
  expect(current.receive).toHaveBeenCalledOnce()
  expect(current.failed).not.toHaveBeenCalled()
  current.data.close()
})

it('refuses to transmit a packet for a different connection or device', () => {
  for (const packet of [incoming, { ...outgoing, connectionId: 'another' }]) {
    const writer = connect()
    writer.attach()
    expect(() => writer.data.send(packet)).toThrow('Relay send failed')
    expect(writer.sent.map((frame) => frame.type)).toEqual(['relay.attach'])
    expect(writer.failed).toHaveBeenCalledOnce()
  }
})

it('expires unopened and pending attaches and ignores callbacks after cancellation', () => {
  const unopened = connect()
  const pending = connect()
  pending.socket.onOpen()
  const cancelled = connect()
  cancelled.data.close()
  vi.advanceTimersByTime(15_000)
  for (const connection of [unopened, pending, cancelled]) {
    connection.attach()
    expect(connection.ready).not.toHaveBeenCalled()
    expect(connection.socket.close).toHaveBeenCalledOnce()
  }
  expect(unopened.failed).toHaveBeenCalledOnce()
  expect(pending.failed).toHaveBeenCalledOnce()
  expect(cancelled.failed).not.toHaveBeenCalled()
  expect(cancelled.sent).toEqual([])
})

it('requires fresh data pongs for renewal and retires a blackholed socket', () => {
  const first = connect()
  const second = connect()
  first.attach()
  second.attach()
  vi.advanceTimersByTime(20_000)
  const probe = first.sent.at(-1)
  if (probe?.type !== 'ping') {
    throw new Error('Missing data heartbeat')
  }
  first.push('pong', probe.payload)
  second.push('pong', probe.payload)
  second.push('ping', { nonce: 'unsolicited' })
  vi.advanceTimersByTime(5_000)
  expect(first.data.healthy()).toBe(true)
  expect(second.data.healthy()).toBe(false)
  vi.advanceTimersByTime(20_000)
  first.push('pong', probe.payload)
  expect(first.data.healthy()).toBe(false)
  first.data.close()
  vi.advanceTimersByTime(35_000)
  expect(first.failed).not.toHaveBeenCalled()
  expect(second.failed).toHaveBeenCalledOnce()
  expect(second.socket.close).toHaveBeenCalledOnce()
})

it('applies negotiated limits to attach, incoming and outgoing frames', () => {
  const tiny = connect({ ...initialLimits, maxControlFrameBytes: 32 })
  tiny.socket.onOpen()
  expect(tiny.sent).toEqual([])
  expect(tiny.failed).toHaveBeenCalledOnce()
  const limits = { ...initialLimits, maxRelayFrameBytes: 32 }
  const reader = connect(limits)
  reader.attach()
  reader.push('relay', incoming)
  expect(reader.receive).not.toHaveBeenCalled()
  expect(reader.failed).toHaveBeenCalledOnce()
  const writer = connect(limits)
  writer.attach()
  expect(() => writer.data.send(outgoing)).toThrow('Relay send failed')
  expect(writer.failed).toHaveBeenCalledOnce()
})

it('never forwards parser or socket errors, even if the message contains a credential', () => {
  const writer = connect()
  writer.send.mockImplementationOnce((text) => {
    throw new Error(text)
  })
  writer.socket.onOpen()
  expect(writer.failed.mock.calls).toEqual([[]])
  const reader = connect()
  reader.attach()
  const text = encodeFrame('relay', incoming, initialLimits)
  reader.socket.onText(text.replace('"counter":0', '"counter":1,"counter":0'))
  expect(reader.failed.mock.calls).toEqual([[]])
  expect(reader.receive).not.toHaveBeenCalled()
})
