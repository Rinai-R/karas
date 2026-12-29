import type { RemoteLink, RemoteOptions, RemotePath } from './contract'
import type { ControlApi } from './control-api'
import type { Frame, Payload, SendControl, initialLimits } from './control-protocol'
import { createLease, validTicket, type ControlLease } from './control-lease'
import { openRelayData, parseRelayAssignment, type RelayData } from './relay-data'
import { PairingAuthError } from './pairing-wire'
import { HANDSHAKE_TIMEOUT_MS, negotiateTransport } from './control-rtc'
import { timedDiagnostics } from './diagnostics'
import { createNoise } from './noise'
import { decodeBase64Url, encodeBase64Url } from './pairing-encoding'

export type Connection = {
  id: string
  start(): void
  detach(): string | undefined
  resume(capabilities: string[], paths: RemotePath[]): boolean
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
  limits: typeof initialLimits
  capabilities: string[]
  invitation: Payload
  fail(reason: string): void
  send: SendControl
  ended(): void
}

export function createConnection({
  options,
  api,
  id,
  paths,
  timeout,
  limits,
  capabilities,
  invitation,
  fail,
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
  const assignment = capabilities.includes('transport.relay.attach')
    ? parseRelayAssignment(invitation)
    : undefined
  let data: RelayData | undefined
  let lease: ControlLease | undefined
  let pending: Packet | undefined
  let deadline: ReturnType<typeof setTimeout> | undefined

  function transmit(type: string, payload: Payload): void {
    if (!closed) {
      send(type, { ...payload, connectionId: id, targetDeviceId: binding.peer.deviceId })
    }
  }

  function close(
    reason: 'local-timeout' | 'local-close' | 'negotiation-failed' | 'remote-close' = 'local-close',
    notify = true
  ): void {
    if (closed) {
      return
    }
    closed = true
    diagnose?.({ event: 'link', state: 'closed', reason })
    clearTimeout(deadline)
    lease?.close(notify)
    data?.close()
    transport.close()
    ended()
    link?.onClose()
  }

  function deliver(bytes: Packet): void {
    if (closed || !link || bytes.length > 65535 || (lease && !lease.valid())) {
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
    const reply = client ? undefined : encodeBase64Url(noise.write())
    clearTimeout(deadline)
    link = {
      path,
      close,
      onClose: close,
      onData() {
        close()
      },
      send(packet) {
        if (closed || (lease && !lease.valid())) {
          throw new Error('Remote link closed')
        }
        try {
          const encrypted = noise.encrypt(packet)
          if (path === 'relay') {
            const payload = { counter: outgoing++, ciphertext: encodeBase64Url(encrypted) }
            if (data) {
              data.send({ ...payload, connectionId: id, targetDeviceId: binding.peer.deviceId })
            } else {
              transmit('relay', payload)
            }
          } else {
            transport.send(encrypted)
          }
        } catch (error) {
          close()
          throw error
        }
      }
    }
    const ticket =
      path === 'relay' ? data && invitation.relayRecoveryTicket : invitation.recoveryTicket
    if (validTicket(ticket) && capabilities.includes(resumeCapability())) {
      lease = createLease(
        id,
        ticket,
        send,
        () => !closed && (data?.healthy() ?? transport.healthy()),
        close
      )
    }
    if (reply) {
      transmit('secure.handshake', { step: 2, data: reply })
    }
    if (!closed) {
      lease?.start()
    }
    if (!closed) {
      diagnose?.({ event: 'link', state: 'connected', path: link.path })
      options.onLink(link)
    }
  }

  function resumeCapability() {
    return path === 'relay' ? 'transport.relay.resume.v1' : 'transport.webrtc.resume.v1'
  }

  function ready(selected: RemotePath) {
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

  function receiveRelay({ payload }: Frame) {
    if (
      path !== 'relay' ||
      payload.connectionId !== id ||
      payload.targetDeviceId !== binding.local.deviceId ||
      payload.counter !== incoming++ ||
      typeof payload.ciphertext !== 'string' ||
      payload.ciphertext.length > 87380
    ) {
      return close()
    }
    deliver(decodeBase64Url(payload.ciphertext))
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
    async ice(signal) {
      try {
        return await api.ice(id, signal)
      } catch (error) {
        if (!closed && !signal.aborted && error instanceof PairingAuthError) {
          fail(error.message === 'DEVICE_REVOKED' ? 'DEVICE_REVOKED' : 'AUTH_INVALID')
        }
        throw error
      }
    },
    ready(selected) {
      if (closed) {
        return
      }
      if (selected !== 'relay' || !assignment) {
        return ready(selected)
      }
      data = openRelayData({
        options,
        id,
        assignment,
        limits,
        ready: () => ready('relay'),
        receive: receiveRelay,
        failed: () => close('remote-close')
      })
    }
  })

  return {
    id,
    close,
    start: transport.start,
    detach: () => lease?.detach(),
    resume(next, allowed) {
      if (
        !path ||
        !allowed.includes(path) ||
        !next.includes(resumeCapability()) ||
        (data && !next.includes('transport.relay.attach')) ||
        !lease?.valid()
      ) {
        return false
      }
      lease.resume()
      return true
    },
    receive(frame) {
      if (closed) {
        return
      }
      const { type, payload } = frame
      if (type === 'connection.lease.ack') {
        return lease?.acknowledge(payload)
      }
      if (type === 'connection.lease.close' && lease) {
        return close('remote-close', false)
      }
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
          if (data) {
            return close()
          }
          receiveRelay(frame)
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
