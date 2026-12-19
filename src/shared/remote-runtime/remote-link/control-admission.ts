import type { RemoteOptions, RemotePath } from './contract'
import type { ControlApi } from './control-api'
import { createConnection, type Connection } from './control-link'
import type { Frame, Payload, SendControl } from './control-protocol'

export type Admission = {
  start(): void
  receive(frame: Frame): void
  close(): void
}

type Settings = {
  options: RemoteOptions
  api: ControlApi
  send: SendControl
  paths: RemotePath[]
  timeout: number
  preflightVerify?: Promise<boolean>
  fail(reason: string): void
}

export function createAdmission(settings: Settings): Admission {
  const { api, options, paths, send, fail } = settings
  const client = options.role === 'client'
  const { peer } = options.binding
  let active: Connection | undefined
  let pending: { id?: string; controller: AbortController } | undefined
  let requested = false
  let deadline: ReturnType<typeof setTimeout> | undefined
  let closed = false

  function accept(id: string, allowed: RemotePath[]): void {
    active?.close()
    const connection = createConnection({
      ...settings,
      id,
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

  async function authorize(allowed: RemotePath[], id?: string): Promise<void> {
    pending?.controller.abort()
    const controller = new AbortController()
    pending = { id, controller }
    const verified = await (settings.preflightVerify ??
      api.verify(controller.signal).catch(() => false))
    if (controller.signal.aborted) {
      return
    }
    pending = undefined
    if (id) {
      if (verified) {
        accept(id, allowed)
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
    const allowed = paths.filter((path) => Array.isArray(preferred) && preferred.includes(path))
    if (
      payload.authorization !== 'account' ||
      payload.clientDeviceId !== peer.deviceId ||
      payload.clientIdentityKey !== peer.identityKey ||
      !allowed.length ||
      payload.relayTicket !== undefined
    ) {
      send('connect.rejected', { connectionId: id })
      return
    }
    void authorize(allowed, id).catch(() => fail('CONNECTION_FAILED'))
  }

  return {
    start() {
      if (client) {
        void authorize(paths).catch(() => fail('CONNECTION_FAILED'))
      }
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
        if (!requested || active || payload.relayTicket !== undefined) {
          return fail('INVALID_MESSAGE')
        }
        clearTimeout(deadline)
        accept(id, paths)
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
