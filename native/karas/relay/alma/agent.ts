import { createHash } from 'node:crypto'
import { setTimeout as delay } from 'node:timers/promises'
import { deriveRoutingToken } from './relayE2E/crypto'
import { E2ESession } from './relayE2E/session'

interface Request {
  path: string
  body?: Uint8Array
  signal: AbortSignal
  head(headers: Record<string, string>): Promise<void>
  write(bytes: Uint8Array): Promise<void>
}

type Handler = (request: Request) => Promise<unknown>
type Frame = Record<string, unknown>

// Restricted adaptation of Alma's RelayE2EResponder. No HTTP or WS proxy to localhost.
class Responder {
  readonly session: E2ESession
  private calls = new Map<string, AbortController>()
  private closed = false
  private timer: NodeJS.Timeout
  private handle: Handler
  private ws: WebSocket

  constructor(code: string, ws: WebSocket, handle: Handler, send: (data: string | Uint8Array) => void, drop: () => void) {
    this.ws = ws
    this.handle = handle
    this.timer = setTimeout(drop, 20_000)
    this.session = new E2ESession({
      role: 'responder', code, send,
      onReady: () => clearTimeout(this.timer),
      onFrame: frame => {
        const id = frame.id
        if (this.closed || typeof id !== 'string') return
        if (frame.t === 'hcancel') {
          this.calls.get(id)?.abort()
        } else if (frame.t === 'hreq' && !this.calls.has(id)) {
          void this.respond(id, frame).catch(drop)
        } else {
          drop()
        }
      },
      onError: drop
    })
  }

  private async respond(id: string, frame: Frame) {
    const controller = new AbortController()
    const { signal } = controller
    this.calls.set(id, controller)
    let sent = false
    const head = (headers: Record<string, string>) => {
      sent = true
      return this.session.sendFrame({ t: 'hres', id, status: 200, headers })
    }
    const write = async (bytes: Uint8Array) => {
      const size = 32 * 1024
      for (let offset = 0; offset < bytes.length; offset += size) {
        while (!signal.aborted && this.ws.bufferedAmount > 1024 * 1024) await delay(10)
        if (signal.aborted) return
        await this.session.sendFrame({ t: 'hchunk', id, b: bytes.subarray(offset, offset + size) })
      }
    }
    try {
      if (frame.method !== 'POST' || frame.stream || typeof frame.path !== 'string') {
        throw new Error('Unsupported Alma request')
      }
      const body = frame.b instanceof Uint8Array ? frame.b : undefined
      const value = await this.handle({ path: frame.path, body, signal, head, write })
      if (signal.aborted) return
      if (!sent) await head({ 'content-type': 'application/json' })
      if (value !== undefined) await write(Buffer.from(JSON.stringify(value)))
      if (!signal.aborted) await this.session.sendFrame({ t: 'hend', id })
    } catch (error) {
      if (signal.aborted) return
      const message = error instanceof Error ? error.message : 'Karas request failed'
      await this.session.sendFrame({ t: 'herr', id, message })
    } finally {
      this.calls.delete(id)
    }
  }

  close() {
    this.closed = true
    clearTimeout(this.timer)
    for (const call of this.calls.values()) call.abort()
    this.calls.clear()
  }
}

// One Alma registration per secret. Invitation and device traffic have disjoint handlers.
export class Agent {
  private url: string
  private key?: string
  private code: string
  private handle: Handler
  private ws?: WebSocket
  private peers = new Map<string, Responder>()
  private retry?: NodeJS.Timeout
  private stopped = false
  error?: string

  constructor(url: string, key: string | undefined, code: string, handle: Handler) {
    this.url = url
    this.key = key
    this.code = code
    this.handle = handle
  }

  get connected() {
    for (const peer of this.peers.values()) if (peer.session.isReady()) return true
    return false
  }

  async start() {
    const tokenHash = createHash('sha256').update(await deriveRoutingToken(this.code)).digest('hex')
    if (this.stopped) throw new Error('Alma registration cancelled')
    const url = this.url.replace(/^http/, 'ws')
    const ws = new WebSocket(`${url}/agent?th=${tokenHash}`)
    this.ws = ws
    const ready = Promise.withResolvers<void>()
    const timeout = setTimeout(() => {
      this.error = 'Alma relay registration timed out'
      ready.reject(new Error(this.error))
      ws.close()
    }, 15_000)
    const send = (frame: Frame) => {
      if (ws.readyState === WebSocket.OPEN && !this.stopped) ws.send(JSON.stringify(frame))
    }
    ws.onopen = () => send({ t: 'register', tokenHash, key: this.key, proto: 1, name: 'Karas' })
    ws.onmessage = event => {
      if (this.stopped) return
      try {
        if (typeof event.data !== 'string') throw new Error('Unexpected binary frame')
        const frame = JSON.parse(event.data)
        if (frame.t === 'registered') {
          clearTimeout(timeout)
          this.error = undefined
          ready.resolve()
        } else if (frame.t === 'error') {
          this.error = 'Alma rejected the registration. Check the relay URL and token.'
          ready.reject(new Error(this.error))
          ws.close()
        } else if (typeof frame.id === 'string') {
          this.receive(ws, frame.id, frame, send)
        }
      } catch {
        ws.close()
      }
    }
    ws.onclose = event => {
      clearTimeout(timeout)
      this.closePeers()
      this.error ??= 'Alma relay disconnected'
      ready.reject(new Error(this.error))
      if (!this.stopped && ![4000, 4002, 4003, 4401].includes(event.code)) {
        this.retry = setTimeout(() => void this.start().catch(() => {}), 5000)
      }
    }
    ws.onerror = () => {
      this.error = 'Could not connect to the Alma relay'
      ready.reject(new Error(this.error))
      ws.close()
    }
    return ready.promise
  }

  private receive(ws: WebSocket, id: string, frame: Frame, send: (frame: Frame) => void) {
    const peer = this.peers.get(id)
    if (frame.t === 'hreq') {
      send({ t: 'hres', id, status: 403, headers: {} })
      send({ t: 'hend', id })
    } else if (frame.t === 'wopen') {
      if (peer || frame.path !== '/__alma_e2e__') {
        send({ t: 'werr', id, message: 'Encrypted Alma tunnel required' })
        return
      }
      const responder = new Responder(this.code, ws, this.handle, data => {
        if (this.peers.get(id) !== responder) return
        if (typeof data === 'string') send({ t: 'wmsg', id, s: data })
        else send({ t: 'wmsg', id, b: Buffer.from(data.buffer, data.byteOffset, data.byteLength).toString('base64') })
      }, () => {
        if (this.peers.get(id) !== responder) return
        responder.close()
        this.peers.delete(id)
        send({ t: 'wclose', id, code: 1008 })
      })
      this.peers.set(id, responder)
      send({ t: 'wopened', id })
    } else if (frame.t === 'wmsg' && peer) {
      if (typeof frame.s === 'string') void peer.session.onMessage(frame.s)
      else if (typeof frame.b === 'string') void peer.session.onMessage(Buffer.from(frame.b, 'base64'))
    } else if (frame.t === 'wclose' && peer) {
      peer.close()
      this.peers.delete(id)
    }
  }

  private closePeers() {
    for (const peer of this.peers.values()) peer.close()
    this.peers.clear()
  }

  close() {
    this.stopped = true
    clearTimeout(this.retry)
    this.closePeers()
    this.ws?.close()
  }
}
