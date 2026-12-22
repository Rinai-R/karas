import type { SendControl } from './control-protocol'
import type { RemoteDiagnostics } from './diagnostics'
import { uuidV7 } from './pairing-encoding'

// Nonces and samples belong to one authenticated control socket, never to its successor.
export class ControlHeartbeat {
  private readonly outstanding = new Map<string, number>()
  private lastPong = Date.now()
  private lastSample?: number
  private readonly timer: ReturnType<typeof setInterval>
  private readonly intervalMs: number
  private readonly diagnose?: RemoteDiagnostics

  constructor(
    intervalMs: number,
    send: SendControl,
    timeout: () => void,
    diagnose?: RemoteDiagnostics
  ) {
    this.intervalMs = intervalMs
    this.diagnose = diagnose
    this.timer = setInterval(() => {
      const missed = this.outstanding.size
      if (missed) {
        diagnose?.({ event: 'heartbeat', missed, intervalMs })
        if (Date.now() - this.lastPong >= intervalMs * 3) {
          return timeout()
        }
      }
      const nonce = uuidV7()
      this.outstanding.set(nonce, Date.now())
      send('ping', { nonce })
    }, intervalMs)
  }

  receive(type: 'ping' | 'pong', nonce: unknown, send: SendControl): void {
    if (typeof nonce !== 'string' || !nonce) {
      throw new Error('Invalid heartbeat nonce')
    }
    if (type === 'ping') {
      return send('pong', { nonce })
    }
    const sent = this.outstanding.get(nonce)
    if (sent === undefined) {
      return
    }
    const now = Date.now()
    if (
      this.lastSample === undefined ||
      this.outstanding.size > 1 ||
      now - this.lastSample >= 300_000
    ) {
      this.diagnose?.({
        event: 'heartbeat',
        missed: 0,
        rttMs: now - sent,
        intervalMs: this.intervalMs
      })
      this.lastSample = now
    }
    this.outstanding.clear()
    this.lastPong = now
  }

  close(): void {
    clearInterval(this.timer)
  }
}
