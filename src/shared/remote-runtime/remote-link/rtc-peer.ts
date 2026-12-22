import type { RemoteRtcFactory, RemoteSignal } from './contract'
import { nominatedPath } from './rtc-path'
import { peerState, type CloseSource } from './diagnostics'

type Options = Parameters<RemoteRtcFactory>[0]
type Description = { type: 'offer' | 'answer'; sdp: string }
type Candidate = { candidate: string; sdpMid?: string | null; sdpMLineIndex?: number | null }

type Channel = {
  label: string
  ordered: boolean
  maxRetransmits?: number | null
  maxPacketLifeTime?: number | null
  binaryType?: string
  readyState: string
  bufferedAmount: number
  close(): void
  addEventListener(event: 'open' | 'close' | 'error', listener: () => void): void
  addEventListener(event: 'message', listener: (event: { data: unknown }) => void): void
}

type Peer<C extends Channel> = {
  connectionState: string
  iceConnectionState: string
  createDataChannel(label: string, init: { ordered: true }): C
  getStats(): Promise<unknown>
  createOffer(): Promise<{ sdp?: string }>
  createAnswer(): Promise<{ sdp?: string }>
  setLocalDescription(description: Description): Promise<unknown>
  setRemoteDescription(description: Description): Promise<void>
  addIceCandidate(candidate: Candidate): Promise<void>
  close(): void | Promise<void>
  addEventListener(
    event: 'connectionstatechange' | 'iceconnectionstatechange',
    listener: () => void
  ): void
  addEventListener(event: 'datachannel', listener: (event: { channel: C }) => void): void
  addEventListener(
    event: 'icecandidate',
    listener: (event: { candidate?: Candidate | null }) => void
  ): void
}

// DataChannel label mandated by the v1 wire protocol.
const LABEL = 'dsh'
const MAX_CANDIDATES = 256
const MAX_BUFFERED_BYTES = 8 * 1024 * 1024

export function rtcConfiguration({ mode, iceServers }: Options) {
  const iceTransportPolicy: 'relay' | 'all' = mode === 'turn' ? 'relay' : 'all'
  return { iceServers, iceTransportPolicy }
}

function parseCandidate(value: unknown): Candidate {
  if (
    !value ||
    typeof value !== 'object' ||
    !('candidate' in value) ||
    typeof value.candidate !== 'string' ||
    !value.candidate.startsWith('candidate:') ||
    value.candidate.length > 2048 ||
    /[\r\n]/.test(value.candidate)
  ) {
    throw new Error('Invalid remote ICE candidate')
  }
  const mid = 'sdpMid' in value ? value.sdpMid : null
  const index = 'sdpMLineIndex' in value ? value.sdpMLineIndex : null
  if ((mid != null && typeof mid !== 'string') || (index != null && index !== 0)) {
    throw new Error('Invalid remote ICE media section')
  }
  return { candidate: value.candidate, sdpMid: mid, sdpMLineIndex: 0 }
}

export function attachRtcPeer<C extends Channel>(
  options: Options,
  peer: Peer<C>,
  sendBinary: (channel: C, data: Uint8Array) => void,
  beforeGather?: () => void
): ReturnType<RemoteRtcFactory> {
  const client = options.role === 'client'
  let closed = false
  let opened = false
  let channel: C | undefined
  let disconnected: ReturnType<typeof setTimeout> | undefined
  const { diagnose } = options
  let localSent = false
  let remoteReceived = false
  let candidateCount = 0
  const localIce: Candidate[] = []
  const remoteIce: Candidate[] = []

  function close(reason: CloseSource = 'local-close'): void {
    if (closed) {
      return
    }
    closed = true
    clearTimeout(disconnected)
    diagnose?.({
      event: 'channel',
      state: 'closed',
      reason,
      bufferedAmount: channel?.bufferedAmount ?? 0
    })
    channel?.close()
    void peer.close()
  }

  function fail(reason: CloseSource = 'negotiation-failed'): void {
    if (!closed) {
      close(reason)
      options.onClose()
    }
  }

  function open(): void {
    if (!closed && !opened) {
      opened = true
      diagnose?.({ event: 'channel', state: 'open', bufferedAmount: channel?.bufferedAmount ?? 0 })
      const needsPath =
        client && options.mode !== 'turn' && options.iceServers.some((server) => server.credential)
      if (!needsPath) {
        options.onOpen(options.mode)
      }
      // Only mixed-route initiators need stats to proceed. Observing a fixed route must never delay it.
      if (!closed && (needsPath || diagnose)) {
        void peer
          .getStats()
          .then((report) => {
            if (closed) {
              return
            }
            const path = nominatedPath(report, diagnose)
            if (needsPath) {
              options.onOpen(path)
            }
          })
          .catch(() => {
            if (needsPath) {
              fail()
            }
          })
      }
    }
  }

  function attach(next: C): void {
    if (
      closed ||
      channel ||
      next.label !== LABEL ||
      !next.ordered ||
      (next.maxPacketLifeTime ?? -1) >= 0 ||
      (next.maxRetransmits ?? -1) >= 0
    ) {
      next.close()
      fail()
      return
    }
    channel = next
    if ('binaryType' in next) {
      next.binaryType = 'arraybuffer'
    }
    next.addEventListener('open', open)
    next.addEventListener('close', () => fail('remote-close'))
    next.addEventListener('error', () => fail('channel-error'))
    next.addEventListener('message', ({ data }) => {
      if (closed) {
        return
      }
      if (data instanceof Uint8Array) {
        options.onData(data)
      } else if (data instanceof ArrayBuffer) {
        options.onData(new Uint8Array(data))
      } else {
        fail()
      }
    })
    if (next.readyState === 'open') {
      open()
    }
  }

  function checkState(event: 'ice' | 'connection'): void {
    if (closed) {
      return
    }
    const { connectionState, iceConnectionState } = peer
    diagnose?.({ event, state: peerState(event === 'ice' ? iceConnectionState : connectionState) })
    if (iceConnectionState === 'failed' || connectionState === 'failed') {
      fail('ice-failed')
    } else if (iceConnectionState === 'closed' || connectionState === 'closed') {
      fail('remote-close')
    } else if (connectionState === 'disconnected' || iceConnectionState === 'disconnected') {
      // Both state machines can report the same radio handoff. Share one bounded recovery window.
      disconnected ??= setTimeout(() => fail('local-timeout'), 8_000)
    } else {
      clearTimeout(disconnected)
      disconnected = undefined
    }
  }
  peer.addEventListener('connectionstatechange', () => checkState('connection'))
  peer.addEventListener('iceconnectionstatechange', () => checkState('ice'))
  peer.addEventListener('datachannel', ({ channel }) => attach(channel))

  function sendIce({ candidate, sdpMid, sdpMLineIndex }: Candidate): void {
    if (!closed) {
      options.signal({
        type: 'signal.ice',
        payload: { candidate: { candidate, sdpMid, sdpMLineIndex } }
      })
    }
  }
  peer.addEventListener('icecandidate', ({ candidate }) => {
    if (closed || !candidate?.candidate) {
      return
    }
    if (localSent) {
      sendIce(candidate)
    } else {
      localIce.push(candidate)
    }
  })

  async function publishDescription(): Promise<void> {
    if (closed) {
      return
    }
    if (client) {
      attach(peer.createDataChannel(LABEL, { ordered: true }))
    }
    const { sdp } = await (client ? peer.createOffer() : peer.createAnswer())
    if (closed || !sdp) {
      fail()
      return
    }
    beforeGather?.()
    // Some stacks only resolve after gathering finishes. Let the responder gather concurrently.
    const applied = peer.setLocalDescription({ type: client ? 'offer' : 'answer', sdp })
    options.signal({ type: client ? 'signal.offer' : 'signal.answer', payload: { sdp } })
    localSent = true
    for (const candidate of localIce) {
      sendIce(candidate)
    }
    localIce.length = 0
    await applied
  }

  async function receive({ type, payload }: RemoteSignal): Promise<void> {
    if (closed) {
      return
    }
    if (type === 'signal.ice') {
      const candidate = parseCandidate(payload.candidate)
      if (remoteReceived) {
        await peer.addIceCandidate(candidate)
      } else {
        remoteIce.push(candidate)
      }
      return
    }
    const { sdp } = payload
    if (
      remoteReceived ||
      type !== (client ? 'signal.answer' : 'signal.offer') ||
      typeof sdp !== 'string' ||
      sdp.length > 65536 ||
      !/^m=application /m.test(sdp) ||
      sdp.match(/^m=/gm)?.length !== 1
    ) {
      fail()
      return
    }
    await peer.setRemoteDescription({ type: client ? 'answer' : 'offer', sdp })
    remoteReceived = true
    for (const candidate of remoteIce) {
      if (closed) {
        return
      }
      await peer.addIceCandidate(candidate)
    }
    remoteIce.length = 0
    if (!closed && !client) {
      await publishDescription()
    }
  }

  let pending = client
    ? Promise.resolve()
        .then(publishDescription)
        .catch(() => fail())
    : Promise.resolve()
  return {
    healthy: () => !closed && channel?.readyState === 'open' && disconnected === undefined,
    receive(frame) {
      if (closed) {
        return
      }
      if (frame.type === 'signal.ice' && ++candidateCount > MAX_CANDIDATES) {
        fail()
        return
      }
      pending = pending.then(() => receive(frame)).catch(() => fail())
    },
    send(data) {
      if (closed || channel?.readyState !== 'open') {
        return fail('channel-error')
      }
      if (channel.bufferedAmount + data.byteLength > MAX_BUFFERED_BYTES) {
        return fail('buffer-full')
      }
      try {
        sendBinary(channel, data)
      } catch {
        // A failed send loses a Noise nonce. This pipe cannot carry another frame.
        fail('channel-error')
      }
    },
    close
  }
}
