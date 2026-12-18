import { expect, it, vi } from 'vitest'
import type { RemoteLink, RemotePacket, RemoteStream } from './contract'
import { acceptRemoteStreams, canAcceptOpen, createRemoteStreams } from './streams'

function peers() {
  const received: RemoteStream[] = []
  const shutdown = vi.fn()
  const host: RemoteLink = {
    path: 'relay',
    onData: vi.fn(),
    onClose: vi.fn(),
    send: (frame) => phone.onData(frame),
    close: () => phone.onClose()
  }
  const phone: RemoteLink = {
    path: 'relay',
    onData: vi.fn(),
    onClose: vi.fn(),
    send: (frame) => host.onData(frame),
    close: () => host.onClose()
  }
  const sessions = createRemoteStreams(phone, shutdown)
  const stop = acceptRemoteStreams(host, (stream) => received.push(stream))
  return { received, shutdown, host, phone, sessions, stop }
}

it('cancels one RPC subscription without interrupting another or changing binary and UTF-8 frames', () => {
  const { sessions, received, stop, shutdown } = peers()
  const first = sessions.open()
  const second = sessions.open()
  const events: RemotePacket[] = []
  const cancelled = vi.fn()
  received[0].onClose = cancelled
  received[1].onData = (data) => received[1].send(data)
  second.onData = (data) => events.push(data)
  first.close()
  first.close()
  expect(cancelled).toHaveBeenCalledTimes(1)
  expect(() => first.send('unexpected')).toThrow()
  const message = 'streaming 确认'.repeat(3000)
  const binary = new Uint8Array(40_000).fill(23).subarray(5)
  second.send(message)
  second.send(binary)
  second.send('')
  expect(events).toEqual([message, binary, ''])
  const closed = vi.fn()
  second.onClose = closed
  stop()
  stop()
  expect(closed).toHaveBeenCalledTimes(1)
  expect(shutdown).toHaveBeenCalledTimes(1)
  expect(() => sessions.open()).toThrow()
})

it('ignores late response fragments after cancellation and never reuses their stream id', () => {
  const { sessions, host, phone, received, shutdown } = peers()
  const stream = sessions.open()
  const frames: Uint8Array[] = []
  host.send = (frame) => frames.push(frame)
  received[0].send('message'.repeat(9000))
  phone.onData(frames.shift() ?? new Uint8Array(0))
  stream.close()
  const next = sessions.open()
  next.onData = vi.fn()
  for (const frame of frames) {
    phone.onData(frame)
  }
  expect(next.onData).not.toHaveBeenCalled()
  expect(shutdown).not.toHaveBeenCalled()
})

it('bounds the stream count, client messages and server reassembly before allocation', () => {
  const { sessions, host, phone, shutdown } = peers()
  const stream = sessions.open()
  expect(() => stream.send(new Uint8Array(1024 * 1024 + 1))).toThrow('FRAME_TOO_LARGE')
  for (let i = 1; i < 32; i++) {
    sessions.open()
  }
  expect(() => sessions.open()).toThrow()
  phone.send = (frame) => {
    new DataView(frame.buffer).setUint32(5, 0xffffffff)
    host.onData(frame)
  }
  stream.send('invalid')
  expect(shutdown).toHaveBeenCalledTimes(1)
})

it('allows the next inbound OPEN only on the accepting side', () => {
  // The outer frame handler also closes on callback errors. Check admission before allocation.
  expect(canAcceptOpen(undefined, 2, 1)).toBe(false)
  expect(canAcceptOpen(vi.fn(), 2, 1)).toBe(true)
  expect(canAcceptOpen(vi.fn(), 1, 1)).toBe(false)
  const { sessions, phone, shutdown } = peers()
  const closed = vi.fn()
  sessions.open().onClose = closed
  const peer = peers()
  peer.sessions.open()
  peer.phone.send = (frame) => phone.onData(frame)
  peer.sessions.open()
  expect(closed).toHaveBeenCalledTimes(1)
  expect(shutdown).toHaveBeenCalledTimes(1)
  expect(() => sessions.open()).toThrow('STREAM_UNAVAILABLE')
})

it('rejects a peer trying to open a reverse stream or send malformed frames', () => {
  const { phone, sessions, shutdown } = peers()
  phone.send = (frame) => phone.onData(frame)
  sessions.open()
  expect(shutdown).toHaveBeenCalledTimes(1)
  for (const size of [0, 8, 9, 12289]) {
    const pair = peers()
    pair.host.onData(new Uint8Array(size))
    expect(pair.shutdown).toHaveBeenCalledTimes(1)
  }
})
