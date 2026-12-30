import type { RemoteLink, RemotePacket, RemoteStream } from './contract'

// Ordered reliable link. Header is opcode, stream id and complete message byte length, big endian.
const OPEN = 1
const CLOSE = 2
const TEXT = 3
const BINARY = 4
const HEADER = 9
const CHUNK = 12 * 1024 - HEADER
const MAX_STREAMS = 32
const MAX_RESPONSE = 8 * 1024 * 1024 + 64
const MAX_REQUEST = 1024 * 1024

function send(link: RemoteLink, id: number, kind: number, data: Uint8Array = new Uint8Array(0)) {
  for (let offset = 0; offset === 0 || offset < data.length; offset += CHUNK) {
    const piece = data.subarray(offset, offset + CHUNK)
    const frame = new Uint8Array(HEADER + piece.length)
    const view = new DataView(frame.buffer)
    frame[0] = kind
    view.setUint32(1, id)
    view.setUint32(5, data.length)
    frame.set(piece, HEADER)
    link.send(frame)
  }
}

export function canAcceptOpen(
  accept: ((stream: RemoteStream) => void) | undefined,
  id: number,
  lastId: number
): accept is (stream: RemoteStream) => void {
  return accept !== undefined && id === lastId + 1
}

function multiplex(link: RemoteLink, onClose: () => void, accept?: (stream: RemoteStream) => void) {
  const active = new Map<number, RemoteStream>()
  let lastId = 0
  let closed = false
  // A sender emits all fragments synchronously. At most one partial frame can exist per direction.
  let pending: { id: number; kind: number; bytes: Uint8Array; offset: number } | undefined

  function shutdown() {
    if (closed) {
      return
    }
    closed = true
    pending = undefined
    link.close()
    for (const stream of active.values()) {
      stream.onClose(true)
    }
    active.clear()
    onClose()
  }

  function transmit(id: number, kind: number, packet?: RemotePacket) {
    const bytes = typeof packet === 'string' ? new TextEncoder().encode(packet) : packet
    if (bytes && bytes.length > (accept ? MAX_RESPONSE : MAX_REQUEST)) {
      throw new Error('FRAME_TOO_LARGE')
    }
    try {
      send(link, id, kind, bytes)
    } catch (error) {
      shutdown()
      throw error
    }
  }

  function add(id: number): RemoteStream {
    if (closed || active.size >= MAX_STREAMS || id > 0xffffffff) {
      throw new Error('STREAM_UNAVAILABLE')
    }
    lastId = id
    const stream: RemoteStream = {
      send(data) {
        if (closed || !active.has(id)) {
          throw new Error('STREAM_CLOSED')
        }
        transmit(id, typeof data === 'string' ? TEXT : BINARY, data)
      },
      close() {
        if (closed || !active.delete(id)) {
          return
        }
        try {
          transmit(id, CLOSE)
        } finally {
          stream.onClose()
        }
      },
      onData: () => {
        throw new Error('STREAM_NOT_READY')
      },
      onClose: () => {}
    }
    active.set(id, stream)
    return stream
  }

  function receive(frame: Uint8Array) {
    if (closed) {
      return
    }
    if (frame.length < HEADER || frame.length > HEADER + CHUNK) {
      return shutdown()
    }
    const view = new DataView(frame.buffer, frame.byteOffset, frame.byteLength)
    const kind = view.getUint8(0)
    const id = view.getUint32(1)
    const length = view.getUint32(5)
    const payload = frame.subarray(HEADER)
    if (
      !id ||
      (pending && (pending.id !== id || pending.kind !== kind || pending.bytes.length !== length))
    ) {
      return shutdown()
    }
    if (kind === OPEN || kind === CLOSE) {
      if (length || payload.length) {
        return shutdown()
      }
      if (kind === OPEN) {
        if (!canAcceptOpen(accept, id, lastId)) {
          return shutdown()
        }
        accept(add(id))
      } else {
        const stream = active.get(id)
        if (id > lastId) {
          return shutdown()
        }
        if (stream && active.delete(id)) {
          stream.onClose()
        }
      }
      return
    }
    if (
      id > lastId ||
      (kind !== TEXT && kind !== BINARY) ||
      length > (accept ? MAX_REQUEST : MAX_RESPONSE)
    ) {
      return shutdown()
    }
    // A local close can race in-flight fragments. IDs are never reused on this link.
    const stream = active.get(id)
    if (!stream) {
      pending = undefined
      return
    }
    if (payload.length !== Math.min(CHUNK, length - (pending?.offset ?? 0))) {
      return shutdown()
    }
    let data = payload
    if (length > CHUNK) {
      pending ??= { id, kind, bytes: new Uint8Array(length), offset: 0 }
      pending.bytes.set(payload, pending.offset)
      pending.offset += payload.length
      if (pending.offset < length) {
        return
      }
      data = pending.bytes
      pending = undefined
    }
    stream.onData(kind === BINARY ? data : new TextDecoder().decode(data))
  }

  link.onClose = shutdown
  link.onData = (frame) => {
    try {
      receive(frame)
    } catch {
      shutdown()
    }
  }
  return {
    open() {
      const id = lastId + 1
      const stream = add(id)
      transmit(id, OPEN)
      return stream
    },
    close: shutdown
  }
}

export function acceptRemoteStreams(
  link: RemoteLink,
  accept: (stream: RemoteStream) => void,
  onClose = (): void => {}
) {
  return multiplex(link, onClose, accept).close
}

export function createRemoteStreams(link: RemoteLink, onClose: () => void) {
  return multiplex(link, onClose)
}
