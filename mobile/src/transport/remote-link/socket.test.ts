import { describe, expect, it, vi } from 'vitest'
import type { RemoteStream } from '../../../../src/shared/remote-runtime/remote-link/contract'
import { RemoteRpcSocket } from './socket'

function makeStream(): RemoteStream {
  return { send: vi.fn(), close: vi.fn(), onData: vi.fn(), onClose: vi.fn() }
}

describe('RPC over a remote stream', () => {
  it('delivers text and binary frames in order and ignores traffic after the link closes', async () => {
    const stream = makeStream()
    const socket = new RemoteRpcSocket(async () => stream)
    const inbound: unknown[] = []
    socket.onmessage = ({ data }) => inbound.push(data)
    socket.onopen = () => socket.send('hello')
    socket.onclose = vi.fn()
    await Promise.resolve()
    const bytes = new TextEncoder().encode('binary')
    stream.onData('ready')
    stream.onData(bytes)
    socket.send(bytes)
    stream.onClose()
    stream.onData('late')
    socket.close()
    expect(inbound).toEqual(['ready', bytes])
    expect(stream.send).toHaveBeenNthCalledWith(1, 'hello')
    expect(stream.send).toHaveBeenNthCalledWith(2, bytes)
    expect(socket.onclose).toHaveBeenCalledExactlyOnceWith({ code: 1006 })
    expect(() => socket.send('late')).toThrow('closed')
  })

  it('aborts the dial and closes an already-resolved stream on immediate cancellation', async () => {
    const stream = makeStream()
    const open = vi.fn(async (_signal: AbortSignal) => stream)
    const socket = new RemoteRpcSocket(open)
    socket.onopen = vi.fn()
    socket.close()
    await Promise.resolve()
    expect(open.mock.calls[0]?.[0].aborted).toBe(true)
    expect(stream.close).toHaveBeenCalledTimes(1)
    expect(socket.onopen).not.toHaveBeenCalled()
  })
})
