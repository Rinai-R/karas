import type { Payload, SendControl } from './control-protocol'
import { uuidV7 } from './pairing-encoding'

const LEASE_MS = 300_000
const ACK_WINDOW_MS = 30_000
const RENEW_MS = 25_000

export function validTicket(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= 4096
}

type Instant = { mono: number; wall: number }
export type ControlLease = {
  valid(): boolean
  start(): void
  acknowledge(payload: Payload): void
  detach(): string | undefined
  resume(): void
  close(notify?: boolean): void
}

function now(): Instant {
  return { mono: performance.now(), wall: Date.now() }
}

// Wall time covers suspension on platforms that pause their monotonic clock during sleep.
function age(start: Instant): number {
  return Math.max(performance.now() - start.mono, Date.now() - start.wall)
}

export function createLease(
  connectionId: string,
  ticket: string,
  send: SendControl,
  healthy: () => boolean,
  expired: () => void
): ControlLease {
  let confirmed = false
  let stopped = false
  let online = true
  let start = now()
  let pending: { requestId: string; sent: Instant } | undefined
  let renewal: ReturnType<typeof setTimeout> | undefined
  let expiry: ReturnType<typeof setTimeout> | undefined

  function stop() {
    stopped = true
    pending = undefined
    clearTimeout(renewal)
    clearTimeout(expiry)
  }

  function valid(): boolean {
    if (!stopped && age(start) >= LEASE_MS) {
      stop()
      expired()
    }
    return !stopped
  }

  function armExpiry() {
    clearTimeout(expiry)
    expiry = setTimeout(
      () => {
        if (valid()) {
          armExpiry()
        }
      },
      Math.ceil(LEASE_MS - age(start))
    )
  }

  function request() {
    clearTimeout(renewal)
    if (!online || !valid()) {
      return
    }
    if (!healthy()) {
      renewal = setTimeout(request, 5000)
      return
    }
    const requestId = uuidV7()
    pending = { requestId, sent: now() }
    renewal = setTimeout(request, ACK_WINDOW_MS)
    send('connection.lease.request', { connectionId, requestId, ticket })
  }

  armExpiry()
  return {
    valid,
    start: request,
    acknowledge(payload: Payload) {
      if (
        !pending ||
        payload.connectionId !== connectionId ||
        payload.requestId !== pending.requestId ||
        payload.leaseMs !== LEASE_MS ||
        !validTicket(payload.ticket) ||
        age(pending.sent) >= ACK_WINDOW_MS ||
        !healthy() ||
        !valid()
      ) {
        return
      }
      // Only the current socket's matched request sets the authorization deadline.
      start = pending.sent
      pending = undefined
      ticket = payload.ticket
      confirmed = true
      armExpiry()
      clearTimeout(renewal)
      renewal = setTimeout(request, Math.max(0, RENEW_MS - age(start)))
    },
    detach() {
      online = false
      pending = undefined
      clearTimeout(renewal)
      return confirmed && valid() && healthy() ? ticket : undefined
    },
    resume() {
      online = true
      request()
    },
    close(notify = true) {
      stop()
      if (online && notify) {
        send('connection.lease.close', { connectionId })
      }
    }
  }
}
