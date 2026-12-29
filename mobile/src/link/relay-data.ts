import type { RemoteControlSocket, RemoteOptions } from './contract'
import {
  decodeFrame,
  encodeFrame,
  type Frame,
  type initialLimits,
  type Payload
} from './control-protocol'
import { uuidV7 } from './pairing-encoding'

export type RelayAssignment = {
  relayEndpoint: string
  relayTicket: string
  relayNodeId: string
  relayEpoch: number
}

export type RelayData = {
  send(payload: Payload): void
  close(): void
  healthy(): boolean
}

type Settings = {
  options: RemoteOptions
  id: string
  assignment: RelayAssignment
  limits: typeof initialLimits
  ready(): void
  receive(frame: Frame): void
  failed(): void
}

function validEndpoint(value: unknown): value is string {
  if (typeof value !== 'string' || !/^wss?:\/\/[^\s\\/?#@]+(?:\/[^\s\\?#]*)?$/i.test(value)) {
    return false
  }
  try {
    const url = new URL(value)
    return (
      url.pathname !== '/ws/v1/connect' &&
      (url.protocol === 'wss:' || ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname))
    )
  } catch {
    return false
  }
}

export function parseRelayAssignment(payload: Payload): RelayAssignment | undefined {
  const { relayEndpoint, relayTicket, relayNodeId, relayEpoch } = payload
  if (
    relayEndpoint === undefined ||
    relayTicket === undefined ||
    relayNodeId === undefined ||
    relayEpoch === undefined
  ) {
    return undefined
  }
  if (
    !validEndpoint(relayEndpoint) ||
    typeof relayTicket !== 'string' ||
    !relayTicket.trim() ||
    typeof relayNodeId !== 'string' ||
    !relayNodeId.trim() ||
    typeof relayEpoch !== 'number' ||
    !Number.isSafeInteger(relayEpoch) ||
    relayEpoch < 0
  ) {
    throw new Error('Invalid relay assignment')
  }
  return { relayEndpoint, relayTicket, relayNodeId, relayEpoch }
}

// Check the unpadded encoding without decoding the Noise packet twice.
function validCiphertext(value: unknown): value is string {
  if (typeof value !== 'string' || !value || /[^A-Za-z0-9_-]/.test(value)) {
    return false
  }
  const remainder = value.length % 4
  return (
    remainder === 0 ||
    (remainder === 2 && /[AQgw]$/.test(value)) ||
    (remainder === 3 && /[AEIMQUYcgkosw048]$/.test(value))
  )
}

export function openRelayData({
  options,
  id,
  assignment,
  limits,
  ready,
  receive,
  failed
}: Settings): RelayData {
  const deviceId = options.binding.local.deviceId
  const peerDeviceId = options.binding.peer.deviceId
  const outstanding = new Map<string, number>()
  let socket: RemoteControlSocket
  let state: 'opening' | 'attaching' | 'ready' | 'closed' = 'opening'
  let deadline: ReturnType<typeof setTimeout> | undefined
  let heartbeat: ReturnType<typeof setInterval> | undefined
  let confirmed = 0

  function close(): void {
    if (state === 'closed') {
      return
    }
    state = 'closed'
    clearTimeout(deadline)
    clearInterval(heartbeat)
    outstanding.clear()
    socket.close()
  }

  function fail(): void {
    if (state !== 'closed') {
      close()
      failed()
    }
  }

  function probe(): void {
    const now = performance.now()
    if (now - confirmed >= 75_000) {
      return fail()
    }
    try {
      const nonce = uuidV7()
      outstanding.set(nonce, now)
      socket.send(encodeFrame('ping', { nonce }, limits))
    } catch {
      fail()
    }
  }

  function relayPayload(payload: Payload, targetDeviceId: string): Payload {
    const { connectionId, counter, ciphertext } = payload
    if (
      connectionId !== id ||
      payload.targetDeviceId !== targetDeviceId ||
      typeof counter !== 'number' ||
      !Number.isSafeInteger(counter) ||
      counter < 0 ||
      !validCiphertext(ciphertext)
    ) {
      throw new Error('Invalid relay packet')
    }
    return { connectionId, targetDeviceId, counter, ciphertext }
  }

  const data: RelayData = {
    close,
    healthy() {
      // Every lease renewal needs fresh evidence from this socket, even after timer suspension.
      return state === 'ready' && performance.now() - confirmed < 25_000
    },
    send(payload) {
      if (state !== 'ready') {
        throw new Error('Relay data socket not ready')
      }
      try {
        socket.send(encodeFrame('relay', relayPayload(payload, peerDeviceId), limits))
      } catch {
        fail()
        throw new Error('Relay send failed')
      }
    }
  }

  try {
    socket = options.socket(assignment.relayEndpoint)
  } catch {
    state = 'closed'
    failed()
    return data
  }
  deadline = setTimeout(fail, 15_000)
  socket.onClose = fail
  socket.onOpen = () => {
    if (state !== 'opening') {
      return
    }
    state = 'attaching'
    try {
      const payload = { connectionId: id, deviceId, peerDeviceId, ticket: assignment.relayTicket }
      socket.send(encodeFrame('relay.attach', payload, limits))
    } catch {
      fail()
    }
  }
  socket.onText = (text) => {
    if (state === 'closed') {
      return
    }
    if (state === 'opening' || typeof text !== 'string') {
      return fail()
    }
    try {
      const { type, payload } = decodeFrame(text, limits)
      if (
        (payload.connectionId !== undefined && payload.connectionId !== id) ||
        (payload.epoch !== undefined && payload.epoch !== assignment.relayEpoch) ||
        (payload.nodeId !== undefined && payload.nodeId !== assignment.relayNodeId)
      ) {
        return fail()
      }
      if (type === 'relay.ready') {
        if (
          state !== 'attaching' ||
          payload.connectionId !== id ||
          payload.epoch !== assignment.relayEpoch ||
          (payload.deviceId !== undefined && payload.deviceId !== deviceId) ||
          (payload.peerDeviceId !== undefined && payload.peerDeviceId !== peerDeviceId)
        ) {
          return fail()
        }
        clearTimeout(deadline)
        state = 'ready'
        confirmed = performance.now()
        heartbeat = setInterval(probe, 10_000)
        return ready()
      }
      if (type === 'ping' || type === 'pong') {
        const { nonce } = payload
        if (typeof nonce !== 'string' || !nonce) {
          return fail()
        }
        if (type === 'ping') {
          socket.send(encodeFrame('pong', { nonce }, limits))
        } else {
          const sent = outstanding.get(nonce)
          if (sent !== undefined) {
            confirmed = sent
            outstanding.clear()
          }
        }
        return
      }
      if (type !== 'relay' || state !== 'ready') {
        // A peer detach is terminal. The Noise session cannot move to another socket.
        return fail()
      }
      receive({ type, payload: relayPayload(payload, deviceId) })
    } catch {
      fail()
    }
  }
  return data
}
