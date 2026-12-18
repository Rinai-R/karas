import type { RemoteControlSocket, RemoteOptions, RemotePath } from './contract'
import { createAdmission, type Admission } from './control-admission'
import { createControlApi, type ControlApi } from './control-api'
import {
  decodeFrame,
  encodeFrame,
  initialLimits,
  negotiate,
  type Payload
} from './control-protocol'
import { clientVersion, uuidV7 } from './pairing-encoding'
import { PairingAuthError } from './pairing-wire'

export function openRemoteControl(options: RemoteOptions): () => void {
  const { binding, role, rtc } = options
  const offered: RemotePath[] = rtc ? ['p2p', 'turn', 'relay'] : ['relay']
  const lifetime = new AbortController()
  let socket: RemoteControlSocket | undefined
  let admission: Admission | undefined
  let heartbeat: ReturnType<typeof setInterval> | undefined
  let deadline: ReturnType<typeof setTimeout> | undefined

  function release(): void {
    clearInterval(heartbeat)
    clearTimeout(deadline)
    const previous = socket
    socket = undefined
    admission?.close()
    admission = undefined
    previous?.close()
  }

  function finish(reason?: string): void {
    if (lifetime.signal.aborted) {
      return
    }
    lifetime.abort()
    release()
    if (reason) {
      options.onClose(reason)
    }
  }

  function connectionFailed(error: unknown): void {
    finish(error instanceof PairingAuthError ? 'AUTH_INVALID' : 'CONNECTION_FAILED')
  }

  async function connect(api: ControlApi, rejected?: string): Promise<void> {
    const accessToken = await api.token(rejected)
    if (lifetime.signal.aborted) {
      return
    }
    const current = options.socket(api.url)
    socket = current
    let limits = initialLimits
    let sentHello = false
    let lastPong = 0
    const outstanding = new Set<string>()
    deadline = setTimeout(() => finish('CONNECTION_TIMEOUT'), 10000)

    function send(type: string, payload: Payload): void {
      if (socket !== current) {
        return
      }
      try {
        current.send(encodeFrame(type, payload, limits))
      } catch (error) {
        finish('CONNECTION_FAILED')
        if (!(error instanceof Error)) {
          throw error
        }
      }
    }

    function rejectedToken(): void {
      if (rejected) {
        return finish('AUTH_INVALID')
      }
      const redial = !admission || role === 'host'
      release()
      if (redial) {
        void connect(api, accessToken).catch(connectionFailed)
      } else {
        void api.token(accessToken).then(() => finish('CONNECTION_FAILED'), connectionFailed)
      }
    }

    function acknowledge(payload: Payload): void {
      if (!sentHello || admission) {
        return finish('INVALID_MESSAGE')
      }
      if (payload.protocol !== 1) {
        return finish('UNSUPPORTED_VERSION')
      }
      const ack = negotiate(payload, offered)
      limits = ack
      clearTimeout(deadline)
      lastPong = Date.now()
      heartbeat = setInterval(() => {
        if (Date.now() - lastPong >= ack.heartbeatIntervalMs * 3) {
          return finish('HEARTBEAT_TIMEOUT')
        }
        const nonce = uuidV7()
        outstanding.add(nonce)
        send('ping', { nonce })
      }, ack.heartbeatIntervalMs)
      admission = createAdmission({
        api,
        options,
        paths: ack.paths,
        timeout: ack.timeout,
        send,
        fail(reason) {
          if (socket === current) {
            finish(reason)
          }
        }
      })
      options.onReady?.()
      admission?.start()
    }

    current.onOpen = () => {
      if (socket !== current || sentHello) {
        return
      }
      sentHello = true
      send('hello', {
        role,
        deviceId: binding.local.deviceId,
        accessToken,
        protocols: [1],
        clientVersion,
        capabilities: offered.map((path) => `transport.${path}`)
      })
    }
    current.onText = (text) => {
      if (socket !== current) {
        return
      }
      try {
        const frame = decodeFrame(text, limits)
        const { type, payload } = frame
        if (type === 'error' && payload.connectionId === undefined) {
          switch (payload.code) {
            case 'TOKEN_EXPIRED':
            case 'AUTH_INVALID':
              return rejectedToken()
            case 'DEVICE_REVOKED':
            case 'CONNECTION_REPLACED':
            case 'UNSUPPORTED_VERSION':
            case 'HOST_OFFLINE':
            case 'MEMBERSHIP_REQUIRED':
              return finish(payload.code)
            default:
              return finish('CONNECTION_FAILED')
          }
        }
        if (type === 'hello.ack') {
          return acknowledge(payload)
        }
        if (!admission) {
          return finish('INVALID_MESSAGE')
        }
        if (type === 'ping' || type === 'pong') {
          const nonce = payload.nonce
          if (typeof nonce !== 'string' || !nonce) {
            return finish('INVALID_MESSAGE')
          }
          if (type === 'ping') {
            send('pong', { nonce })
          } else if (outstanding.has(nonce)) {
            outstanding.clear()
            lastPong = Date.now()
          }
        } else {
          admission.receive(frame)
        }
      } catch (error) {
        finish('INVALID_MESSAGE')
        if (!(error instanceof Error)) {
          throw error
        }
      }
    }
    current.onClose = (code, reason) => {
      if (socket !== current) {
        return
      }
      if (code === 4003) {
        return finish('CONNECTION_REPLACED')
      }
      if (code === 4004) {
        return finish('DEVICE_REVOKED')
      }
      if (
        code === 4002 ||
        (code === 4001 && (reason === 'AUTH_INVALID' || reason === 'TOKEN_EXPIRED'))
      ) {
        return rejectedToken()
      }
      finish('CONNECTION_FAILED')
    }
  }

  void Promise.resolve()
    .then(async () => {
      if (!lifetime.signal.aborted) {
        await connect(createControlApi(options, lifetime.signal))
      }
    })
    .catch(connectionFailed)
  return () => finish()
}
