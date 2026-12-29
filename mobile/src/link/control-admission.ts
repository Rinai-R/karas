import type { RemoteOptions, RemotePath } from './contract'
import type { ControlApi } from './control-api'
import { createConnection, type Connection } from './control-link'
import type { Frame, Payload, SendControl, initialLimits } from './control-protocol'
import { PairingAuthError } from './pairing-wire'

export type Admission = {
  start(): void
  detach(): string | undefined
  resume(next: Negotiated): boolean
  receive(frame: Frame): void
  close(): void
}

type Negotiated = {
  limits: typeof initialLimits
  capabilities: string[]
  paths: RemotePath[]
  timeout: number
}

type Settings = Negotiated & {
  options: RemoteOptions
  api: ControlApi
  send: SendControl
  preflightVerify?: Promise<boolean | PairingAuthError>
  fail(reason: string): void
}

export function createAdmission(settings: Settings): Admission {
  const { api, options, send, fail } = settings
  const client = options.role === 'client'
  const { peer } = options.binding
  let active: Connection | undefined
  let pending: { id?: string; controller: AbortController } | undefined
  let requested = false
  let deadline: ReturnType<typeof setTimeout> | undefined
  let closed = false

  function accept(id: string, allowed: RemotePath[], invitation: Payload): void {
    active?.close()
    const connection = createConnection({
      ...settings,
      id,
      invitation,
      paths: allowed,
      ended() {
        if (active !== connection) {
          return
        }
        active = undefined
        if (client && !closed) {
          fail('CONNECTION_FAILED')
        }
      }
    })
    active = connection
    if (!client) {
      send('connect.accepted', { connectionId: id })
    }
    if (active === connection) {
      connection.start()
    }
  }

  async function authorize(
    allowed: RemotePath[],
    incoming?: { id: string; payload: Payload }
  ): Promise<void> {
    const id = incoming?.id
    pending?.controller.abort()
    const controller = new AbortController()
    pending = { id, controller }
    const verified = await (settings.preflightVerify ??
      api
        .verify(controller.signal)
        .catch((error: unknown) => (error instanceof PairingAuthError ? error : false)))
    if (controller.signal.aborted) {
      return
    }
    pending = undefined
    if (verified instanceof PairingAuthError) {
      return fail(verified.message === 'DEVICE_REVOKED' ? 'DEVICE_REVOKED' : 'AUTH_INVALID')
    }
    if (incoming) {
      if (verified) {
        accept(incoming.id, allowed, incoming.payload)
      } else {
        send('connect.rejected', { connectionId: id })
      }
    } else if (verified) {
      requested = true
      deadline = setTimeout(() => fail('CONNECTION_TIMEOUT'), 15000)
      send('connect.request', { hostDeviceId: peer.deviceId, preferredTransports: allowed })
    } else {
      fail('MEMBERSHIP_REQUIRED')
    }
  }

  function incoming(id: string, payload: Payload): void {
    if (active?.id === id || pending?.id === id) {
      return
    }
    const preferred = payload.preferredTransports
    const allowed = settings.paths.filter(
      (path) => Array.isArray(preferred) && preferred.includes(path)
    )
    if (
      payload.authorization !== 'account' ||
      payload.clientDeviceId !== peer.deviceId ||
      payload.clientIdentityKey !== peer.identityKey ||
      !allowed.length
    ) {
      send('connect.rejected', { connectionId: id })
      return
    }
    void authorize(allowed, { id, payload }).catch(() => fail('CONNECTION_FAILED'))
  }

  return {
    start() {
      if (client) {
        void authorize(settings.paths).catch(() => fail('CONNECTION_FAILED'))
      }
    },
    detach() {
      pending?.controller.abort()
      pending = undefined
      clearTimeout(deadline)
      return active?.detach()
    },
    resume(next) {
      Object.assign(settings, next)
      return active?.resume(next.capabilities, next.paths) ?? false
    },
    receive(frame) {
      if (closed) {
        return
      }
      const { payload, type } = frame
      const id = payload.connectionId
      if (typeof id !== 'string' || !id) {
        return fail('INVALID_MESSAGE')
      }
      if (type === 'error' || type === 'connect.rejected') {
        if (client) {
          if (!active || active.id === id) {
            fail(
              payload.code === 'CONNECTION_REPLACED' ? 'CONNECTION_REPLACED' : 'CONNECTION_FAILED'
            )
          }
          return
        }
        if (pending?.id === id) {
          pending.controller.abort()
          pending = undefined
        }
        if (active?.id === id) {
          active.close()
        }
      } else if (!client && type === 'connect.incoming') {
        incoming(id, payload)
      } else if (client && type === 'connect.accepted') {
        if (!requested || active) {
          return fail('INVALID_MESSAGE')
        }
        clearTimeout(deadline)
        accept(id, settings.paths, payload)
      } else if (active?.id === id) {
        active.receive(frame)
      }
    },
    close() {
      closed = true
      clearTimeout(deadline)
      pending?.controller.abort()
      active?.close()
    }
  }
}
