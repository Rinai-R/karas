import type { RemoteLink, RemoteOptions, RemotePath, RemoteSignal } from './contract'
import type { IceServers } from './control-api'
import type { Frame, SendControl } from './control-protocol'

export const HANDSHAKE_TIMEOUT_MS = 10_000
// Keep the 5s ICE lookup budget plus a second for nomination before using an available relay.
const MOBILE_RTC_BUDGET_MS = 6_000

export type Negotiation = {
  start(): void
  handle(frame: Frame): void
  healthy(): boolean
  send: RemoteLink['send']
  close(): void
}

type Settings = Pick<RemoteOptions, 'rtc' | 'role' | 'dialDeadlineMs' | 'diagnose'> & {
  paths: RemotePath[]
  timeout: number
  ice(signal: AbortSignal): Promise<IceServers>
  signal: SendControl
  ready(path: RemotePath): void
  receive: RemoteLink['onData']
  failed(): void
}

// The signaling server admits one offer per connection. ICE prefers host and reflexive
// candidates over TURN in that offer. The initiator names the nominated pair before IK.
export function negotiateTransport(settings: Settings): Negotiation {
  const { rtc, paths, role, timeout, dialDeadlineMs, signal, failed } = settings
  const client = role === 'client'
  const direct = paths.includes('p2p')
  const turn = paths.includes('turn')
  const controller = new AbortController()
  const pending: RemoteSignal[] = []
  let timer: ReturnType<typeof setTimeout> | undefined
  let peer: ReturnType<NonNullable<typeof rtc>> | undefined
  let selected: RemotePath | undefined
  let opened = false
  let closed = false
  let unavailable = false

  function stopRtc() {
    unavailable = true
    controller.abort()
    pending.length = 0
    peer?.close()
    peer = undefined
  }

  function ready(path: RemotePath) {
    clearTimeout(timer)
    if (client || path !== 'relay') {
      signal('transport.selected', { transport: path })
    }
    settings.ready(path)
  }

  function select(path: RemotePath) {
    if (closed || selected) {
      return
    }
    if (!paths.includes(path)) {
      return failed()
    }
    selected = path
    if (path === 'relay') {
      stopRtc()
      ready(path)
    } else if (unavailable) {
      failed()
    } else if (opened) {
      ready(path)
    }
  }

  function fallback() {
    if (closed || unavailable) {
      return
    }
    if (selected) {
      return failed()
    }
    if (client) {
      select('relay')
    } else {
      stopRtc()
    }
  }

  function begin(servers: IceServers) {
    if (closed || unavailable) {
      return
    }
    const iceServers = servers.filter((server) => (server.credential ? turn : direct))
    if (!rtc || (!direct && !iceServers.some((server) => server.credential))) {
      return fallback()
    }
    const created = rtc({
      diagnose: settings.diagnose,
      role,
      mode: direct ? 'p2p' : 'turn',
      iceServers,
      signal(frame) {
        if (!closed && !unavailable && !selected) {
          signal(frame.type, frame.payload)
        }
      },
      onOpen(path) {
        if (closed || opened || unavailable) {
          return
        }
        opened = true
        if (client) {
          select(path ?? (direct ? 'p2p' : 'turn'))
        } else if (selected) {
          ready(selected)
        }
      },
      onData(bytes) {
        if (!closed && !unavailable) {
          settings.receive(bytes)
        }
      },
      onClose: fallback
    })
    if (closed || unavailable) {
      return created.close()
    }
    peer = created
    for (const frame of pending) {
      created.receive(frame)
    }
    pending.length = 0
  }

  return {
    start() {
      if (!client) {
        timer = setTimeout(failed, Math.min(2147483647, timeout + 15000))
      }
      if (!direct && !turn) {
        return fallback()
      }
      if (client) {
        const wait =
          dialDeadlineMs !== undefined && paths.includes('relay')
            ? Math.min(
                timeout,
                MOBILE_RTC_BUDGET_MS,
                dialDeadlineMs - Date.now() - HANDSHAKE_TIMEOUT_MS
              )
            : timeout
        if (wait <= 0) {
          return fallback()
        }
        timer = setTimeout(fallback, wait)
      }
      if (!turn) {
        return begin([])
      }
      void settings
        .ice(controller.signal)
        .then(begin, () => begin([]))
        .catch(fallback)
    },
    handle({ type, payload }) {
      if (closed || selected) {
        return
      }
      if (type === 'transport.selected') {
        if (client) {
          return
        }
        const path = payload.transport
        if (path !== 'relay' && path !== 'p2p' && path !== 'turn') {
          return failed()
        }
        return select(path)
      }
      if (unavailable) {
        return
      }
      if (type !== 'signal.ice' && type !== 'signal.offer' && type !== 'signal.answer') {
        return failed()
      }
      const frame: RemoteSignal = { type, payload }
      if (peer) {
        peer.receive(frame)
      } else if (pending.length >= 128) {
        failed()
      } else {
        pending.push(frame)
      }
    },
    healthy() {
      return !closed && opened && !!peer && (peer.healthy?.() ?? true)
    },
    send(bytes) {
      if (!peer || !opened || !selected) {
        throw new Error('RTC closed')
      }
      peer.send(bytes)
    },
    close() {
      closed = true
      clearTimeout(timer)
      stopRtc()
    }
  }
}
