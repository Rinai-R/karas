import type { RemoteControlSocket, RemoteOptions } from './contract'
import { createAdmission, type Admission } from './control-admission'
import { createControlApi, type ControlApi } from './control-api'
import { classifyControlClose, controlCloseSource, controlError } from './control-close'
import { ControlHeartbeat } from './control-heartbeat'
import {
  decodeFrame,
  encodeFrame,
  initialLimits,
  negotiate,
  transportOffer,
  type Payload,
  type SendControl
} from './control-protocol'
import { clientVersion } from './pairing-encoding'
import { PairingAuthError } from './pairing-wire'
import { timedDiagnostics } from './diagnostics'

export function openRemoteControl(options: RemoteOptions): () => void {
  const { binding, role, rtc } = options
  const diagnose = timedDiagnostics(options.diagnose)
  const { offered, capabilities } = transportOffer(!!rtc)
  const lifetime = new AbortController()
  let socket: RemoteControlSocket | undefined
  let gatewayUrl: string | undefined
  let admission: Admission | undefined
  let onlineSend: SendControl | undefined
  let heartbeat: ControlHeartbeat | undefined
  let deadline: ReturnType<typeof setTimeout> | undefined
  let retry: ReturnType<typeof setTimeout> | undefined
  let verifyController: AbortController | undefined
  let refreshed = false

  function releaseSocket(): void {
    heartbeat?.close()
    heartbeat = undefined
    clearTimeout(deadline)
    verifyController?.abort()
    verifyController = undefined
    const previous = socket
    socket = undefined
    onlineSend = undefined
    previous?.close()
  }

  function finish(reason?: string, closeCode?: number): void {
    if (lifetime.signal.aborted) {
      return
    }
    diagnose?.({
      event: 'control',
      state: 'closed',
      closeCode,
      reason: controlCloseSource(reason, closeCode)
    })
    lifetime.abort()
    clearTimeout(retry)
    admission?.close()
    admission = undefined
    releaseSocket()
    if (reason) {
      options.onClose(reason)
    }
  }

  function retryControl(api: ControlApi): void {
    releaseSocket()
    const delayMs = Math.round(Math.random() * 15_000)
    diagnose?.({ event: 'retry', delayMs })
    retry = setTimeout(() => dial(api), delayMs)
  }

  function dial(api: ControlApi, rejected?: string): void {
    void connect(api, rejected).catch((error: unknown) => {
      if (lifetime.signal.aborted) {
        return
      }
      if (error instanceof PairingAuthError) {
        return finish(error.message === 'DEVICE_REVOKED' ? 'DEVICE_REVOKED' : 'AUTH_INVALID')
      }
      if (admission?.detach()) {
        return retryControl(api)
      }
      finish('CONNECTION_FAILED')
    })
  }

  async function connect(api: ControlApi, rejected?: string): Promise<void> {
    if (rejected) {
      await api.token(rejected)
    }
    const route = await api.gateway()
    if (lifetime.signal.aborted) {
      return
    }
    if (admission && route.url !== gatewayUrl) {
      return finish('CONNECTION_FAILED')
    }
    gatewayUrl = route.url
    const accessToken = await api.token()
    if (lifetime.signal.aborted) {
      return
    }
    let current: RemoteControlSocket
    try {
      current = options.socket(route.url)
    } catch (error) {
      api.forgetGateway()
      throw error
    }
    socket = current
    let limits = initialLimits
    let sentHello = false
    let acknowledged = false
    let preflightVerify: Promise<boolean | PairingAuthError> | undefined
    deadline = setTimeout(() => lost('CONNECTION_TIMEOUT'), route.cached ? 10_000 : 30_000)

    function lost(reason: string, code?: number): void {
      if (socket !== current || lifetime.signal.aborted) {
        return
      }
      if (!acknowledged && ![401, 403, 429, 4008, 4012].includes(code ?? 0)) {
        api.forgetGateway()
      }
      if (admission?.detach() || (!acknowledged && code === 1013)) {
        return retryControl(api)
      }
      finish(reason, code)
    }

    function send(type: string, payload: Payload): void {
      if (socket !== current) {
        return
      }
      try {
        current.send(encodeFrame(type, payload, limits))
      } catch (error) {
        lost('CONNECTION_FAILED')
        if (!(error instanceof Error)) {
          throw error
        }
      }
    }

    function rejectedToken(explicit = false): void {
      if (refreshed) {
        return finish(explicit ? 'AUTH_INVALID' : 'CONNECTION_FAILED')
      }
      refreshed = true
      const redial = !admission || role === 'host'
      releaseSocket()
      admission?.close()
      admission = undefined
      if (redial) {
        dial(api, accessToken)
      } else {
        void api.token(accessToken).then(
          () => finish('CONNECTION_FAILED'),
          (error: unknown) =>
            finish(error instanceof PairingAuthError ? 'AUTH_INVALID' : 'CONNECTION_FAILED')
        )
      }
    }

    function acknowledge(payload: Payload): void {
      if (!sentHello || acknowledged) {
        return finish('INVALID_MESSAGE')
      }
      if (payload.protocol !== 1) {
        return finish('UNSUPPORTED_VERSION')
      }
      const ack = negotiate(payload, offered)
      limits = ack
      acknowledged = true
      refreshed = false
      api.gatewayOnline()
      onlineSend = send
      clearTimeout(deadline)
      heartbeat = new ControlHeartbeat(
        ack.heartbeatIntervalMs,
        send,
        () => lost('HEARTBEAT_TIMEOUT'),
        diagnose
      )
      const negotiated = {
        paths: ack.paths,
        timeout: ack.timeout,
        limits: ack,
        capabilities: capabilities.filter((name) => ack.capabilities?.includes(name))
      }
      diagnose?.({ event: 'control', state: 'ready' })
      if (admission) {
        if (!admission.resume(negotiated)) {
          finish('CONNECTION_FAILED')
        }
        return
      }
      admission = createAdmission({
        ...negotiated,
        api,
        options,
        send: (type, body) => onlineSend?.(type, body),
        preflightVerify,
        fail: finish
      })
      options.onReady?.()
      admission?.start()
    }

    current.onOpen = () => {
      if (socket !== current || sentHello) {
        return
      }
      sentHello = true
      // A binding owns at most one active tunnel, below the 64-ticket hello limit.
      const ticket = admission?.detach()
      if (admission && !ticket) {
        return finish('CONNECTION_FAILED')
      }
      if (role === 'client' && !ticket) {
        verifyController = new AbortController()
        preflightVerify = api
          .verify(verifyController.signal)
          .catch((error: unknown) => (error instanceof PairingAuthError ? error : false))
      }
      send('hello', {
        role,
        deviceId: binding.local.deviceId,
        accessToken,
        protocols: [1],
        clientVersion,
        capabilities,
        ...(ticket ? { recoveryTickets: [ticket] } : {})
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
          if (payload.code === 'TOKEN_EXPIRED' || payload.code === 'AUTH_INVALID') {
            return rejectedToken(payload.code === 'AUTH_INVALID')
          }
          return finish(controlError(payload.code))
        }
        if (type === 'hello.ack') {
          return acknowledge(payload)
        }
        if (!acknowledged || !admission) {
          return finish('INVALID_MESSAGE')
        }
        if (type === 'ping' || type === 'pong') {
          heartbeat?.receive(type, payload.nonce, send)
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
      onlineSend = undefined
      switch (classifyControlClose(code, reason)) {
        case 'replaced':
          return finish('CONNECTION_REPLACED', code)
        case 'revoked':
          return finish('DEVICE_REVOKED', code)
        case 'refresh':
          return rejectedToken()
        case 'rediscover':
          api.forgetGateway()
          if (!admission) {
            return retryControl(api)
          }
          return finish('CONNECTION_FAILED', code)
        case 'rejected':
          if (!acknowledged && code !== undefined && code < 1000) {
            return lost('CONNECTION_FAILED', code)
          }
          return finish('CONNECTION_FAILED', code)
        case 'heartbeat':
          return lost('HEARTBEAT_TIMEOUT', code)
        case 'shutdown':
        case 'transient':
          return lost('CONNECTION_FAILED', code)
      }
    }
  }

  void Promise.resolve()
    .then(() => {
      if (!lifetime.signal.aborted) {
        dial(createControlApi(options, lifetime.signal))
      }
    })
    .catch(() => finish('CONNECTION_FAILED'))
  return () => finish()
}
