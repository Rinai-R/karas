import type { RemoteLink, RemoteOptions, RemotePath } from './contract'
import type { ControlApi } from './control-api'
import type { Frame, Payload, SendControl } from './control-protocol'
import { HANDSHAKE_TIMEOUT_MS, negotiateTransport } from './control-rtc'
import { timedDiagnostics } from './diagnostics'
import { createNoise } from './noise'
import { decodeBase64Url, encodeBase64Url } from './pairing-encoding'

export type Connection = {
  id: string
  start(): void
  receive(frame: Frame): void
  close(): void
}

type Packet = Parameters<RemoteLink['send']>[0]

type Settings = {
  options: RemoteOptions
  api: ControlApi
  id: string
  paths: RemotePath[]
  timeout: number
  send: SendControl
  ended(): void
}

export function createConnection({
  options,
  api,
  id,
  paths,
  timeout,
  send,
  ended
}: Settings): Connection {
  const { binding, role, rtc } = options
  const diagnose = timedDiagnostics(options.diagnose)
  const noise = createNoise(binding, role, id)
  const client = role === 'client'
  let path: RemotePath | undefined
  let link: RemoteLink | undefined
  let closed = false
  let incoming = 0
  let outgoing = 0
  let pending: Packet | undefined
  let deadline: ReturnType<typeof setTimeout> | undefined

  function transmit(type: string, payload: Payload): void {
    if (!closed) {
      send(type, { ...payload, connectionId: id, targetDeviceId: binding.peer.deviceId })
    }
  }

  function close(
    reason: 'local-timeout' | 'local-close' | 'negotiation-failed' | 'remote-close' = 'local-close'
  ): void {
    if (closed) {
      return
    }
    closed = true
    diagnose?.({ event: 'link', state: 'closed', reason })
    clearTimeout(deadline)
    transport.close()
    ended()
    link?.onClose()
  }

  function deliver(bytes: Packet): void {
    if (!link || bytes.length > 65535) {
      return close()
    }
    try {
      link.onData(noise.decrypt(bytes))
    } catch (error) {
      close()
      if (!(error instanceof Error)) {
        throw error
      }
    }
  }

  function authenticate(): void {
    if (closed || !path || !pending) {
      return
    }
    noise.read(pending)
    pending = undefined
    if (!client) {
      transmit('secure.handshake', { step: 2, data: encodeBase64Url(noise.write()) })
    }
    if (closed) {
      return
    }
    clearTimeout(deadline)
    link = {
      path,
      close,
      onClose: close,
      onData() {
        close()
      },
      send(data) {
        if (closed) {
          throw new Error('Remote link closed')
        }
        try {
          const encrypted = noise.encrypt(data)
          if (path === 'relay') {
            transmit('relay', { counter: outgoing++, ciphertext: encodeBase64Url(encrypted) })
          } else {
            transport.send(encrypted)
          }
        } catch (error) {
          close()
          throw error
        }
      }
    }
    diagnose?.({ event: 'link', state: 'connected', path: link.path })
    options.onLink(link)
  }

  const transport = negotiateTransport({
    diagnose,
    rtc,
    role,
    dialDeadlineMs: options.dialDeadlineMs,
    paths,
    timeout,
    signal: transmit,
    failed: () => close(link ? 'remote-close' : 'negotiation-failed'),
    receive: deliver,
    ice: (signal) => api.ice(id, signal),
    ready(selected) {
      if (closed) {
        return
      }
      path = selected
      deadline = setTimeout(() => close('local-timeout'), HANDSHAKE_TIMEOUT_MS)
      try {
        if (client) {
          transmit('secure.handshake', { step: 1, data: encodeBase64Url(noise.write()) })
        } else {
          authenticate()
        }
      } catch (error) {
        close()
        if (!(error instanceof Error)) {
          throw error
        }
      }
    }
  })

  return {
    id,
    close,
    start: transport.start,
    receive(frame) {
      if (closed) {
        return
      }
      const { type, payload } = frame
      if (payload.targetDeviceId !== binding.local.deviceId) {
        return close()
      }
      try {
        if (type === 'secure.handshake') {
          if (
            link ||
            pending ||
            (client && !path) ||
            payload.step !== (client ? 2 : 1) ||
            typeof payload.data !== 'string'
          ) {
            return close()
          }
          // The responder may see step one before the selection or its local RTC open event.
          pending = decodeBase64Url(payload.data)
          authenticate()
        } else if (type === 'relay') {
          if (
            path !== 'relay' ||
            payload.counter !== incoming++ ||
            typeof payload.ciphertext !== 'string' ||
            payload.ciphertext.length > 87380
          ) {
            return close()
          }
          deliver(decodeBase64Url(payload.ciphertext))
        } else {
          transport.handle(frame)
        }
      } catch (error) {
        close()
        if (!(error instanceof Error)) {
          throw error
        }
      }
    }
  }
}
