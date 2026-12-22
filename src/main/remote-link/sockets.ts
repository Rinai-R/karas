import { WebSocket, type RawData } from 'ws'
import type {
  RemoteControlSocket,
  RemotePacket,
  RemoteStream
} from '../../shared/remote-runtime/remote-link/contract'
import {
  REMOTE_RUNTIME_MAX_INBOUND_FRAME_BYTES,
  REMOTE_RUNTIME_MAX_WEBSOCKET_FRAME_BYTES
} from '../../shared/remote-runtime/remote-runtime-memory-limits'
import { getWebSocketPort } from '../runtime/rpc/server/pairing/network/windows-mobile-firewall'
import { MOBILE_LINK_PROTOCOL } from './protocol'

const HANDSHAKE_TIMEOUT = 10_000
const CONTROL_FRAME_LIMIT = 2 * 1024 * 1024

function bytes(data: RawData): Buffer {
  if (Buffer.isBuffer(data)) {
    return data
  }
  return Array.isArray(data) ? Buffer.concat(data) : Buffer.from(data)
}

export class DesktopControlSocket implements RemoteControlSocket {
  declare onOpen: () => void
  declare onText: (text: string) => void
  declare onClose: RemoteControlSocket['onClose']
  private readonly socket: WebSocket

  constructor(url: string) {
    const socket = new WebSocket(url, {
      maxPayload: CONTROL_FRAME_LIMIT,
      perMessageDeflate: false,
      handshakeTimeout: 30_000,
      followRedirects: false
    })
    this.socket = socket
    socket.on('open', () => this.onOpen())
    socket.on('message', (data, binary) => {
      if (binary) {
        return this.close()
      }
      this.onText(bytes(data).toString('utf8'))
    })
    let upgradeStatus: number | undefined
    socket.on('unexpected-response', (_request, response) => {
      upgradeStatus = response.statusCode
      response.destroy()
      this.close()
    })
    socket.on('error', () => this.close())
    socket.on('close', (code, reason) =>
      this.onClose(upgradeStatus ?? code, reason.toString('utf8'))
    )
  }

  send(text: string): void {
    if (
      this.socket.readyState !== WebSocket.OPEN ||
      this.socket.bufferedAmount + Buffer.byteLength(text) > 4 * CONTROL_FRAME_LIMIT
    ) {
      this.close()
      throw new Error('Remote control socket unavailable')
    }
    this.socket.send(text)
  }

  close(): void {
    this.socket.terminate()
  }
}

// The phone may choose when to open a stream, never its destination or device scope.
export function bridgeMobileStream(
  stream: RemoteStream,
  endpoint: string | null,
  deviceId: string
): void {
  const port = getWebSocketPort(endpoint)
  if (!port) {
    return stream.close()
  }
  const socket = new WebSocket(`ws://127.0.0.1:${port}`, MOBILE_LINK_PROTOCOL + deviceId, {
    maxPayload: REMOTE_RUNTIME_MAX_WEBSOCKET_FRAME_BYTES,
    perMessageDeflate: false,
    handshakeTimeout: HANDSHAKE_TIMEOUT,
    followRedirects: false
  })
  const queue: RemotePacket[] = []
  let queuedBytes = 0
  let closed = false
  function close(): void {
    if (closed) {
      return
    }
    closed = true
    queue.length = 0
    socket.terminate()
    stream.close()
  }
  stream.onClose = close
  stream.onData = (packet) => {
    if (closed) {
      return
    }
    const size = typeof packet === 'string' ? Buffer.byteLength(packet) : packet.byteLength
    if (
      size > REMOTE_RUNTIME_MAX_INBOUND_FRAME_BYTES ||
      socket.bufferedAmount + queuedBytes + size > 2 * REMOTE_RUNTIME_MAX_INBOUND_FRAME_BYTES
    ) {
      return close()
    }
    if (socket.readyState === WebSocket.CONNECTING && queue.length < 64) {
      queue.push(packet)
      queuedBytes += size
    } else if (socket.readyState === WebSocket.OPEN) {
      socket.send(packet)
    } else {
      close()
    }
  }
  socket.on('open', () => {
    for (const packet of queue) {
      socket.send(packet)
    }
    queue.length = 0
    queuedBytes = 0
  })
  socket.on('message', (data, binary) => {
    if (closed) {
      return
    }
    const payload = bytes(data)
    try {
      stream.send(binary ? payload : payload.toString('utf8'))
    } catch (error) {
      if (!(error instanceof Error)) {
        throw error
      }
      close()
    }
  })
  socket.on('close', close)
  socket.on('error', close)
}
