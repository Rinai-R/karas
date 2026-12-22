import type {
  RemoteBinding,
  RemoteControlSocket,
  RemotePath,
  RemoteStream,
  RemoteTokens
} from '../../../../src/shared/remote-runtime/remote-link/contract'
import { openRemoteControl } from '../../../../src/shared/remote-runtime/remote-link/control'
import type { RemoteDiagnostics } from '../../../../src/shared/remote-runtime/remote-link/diagnostics'
import { createRemoteStreams } from '../../../../src/shared/remote-runtime/remote-link/streams'
import { createRemoteRtc } from './rtc'

type SaveTokens = (tokens: RemoteTokens) => Promise<void>
type Connection = { streams: ReturnType<typeof createRemoteStreams>; path: RemotePath }
type Client = ReturnType<typeof dial>
const DIAL_TIMEOUT_MS = 65_000
const clients = new Map<string, Client>()
const terminal = new Map<string, string>()

function controlSocket(url: string): RemoteControlSocket {
  const ws = new WebSocket(url)
  const socket: RemoteControlSocket = {
    send(text) {
      if (ws.readyState !== WebSocket.OPEN || ws.bufferedAmount > 16 * 1024 * 1024) {
        throw new Error('CONTROL_UNAVAILABLE')
      }
      ws.send(text)
    },
    close: () => ws.close(),
    onOpen() {},
    onText() {},
    onClose() {}
  }
  ws.onopen = () => socket.onOpen()
  ws.onmessage = (event) => {
    if (typeof event.data === 'string') {
      socket.onText(event.data)
    } else {
      socket.onClose()
    }
  }
  // WebSocket delivers the close code after error. Only close can distinguish revocation from an outage.
  ws.onclose = (event) => socket.onClose(event.code, event.reason)
  return socket
}

function dial(binding: RemoteBinding, saveTokens: SaveTokens, diagnose?: RemoteDiagnostics) {
  const id = binding.local.deviceId
  let current: Connection | undefined
  let stopped = false
  let dispose: (() => void) | undefined
  let fail: (error: Error) => void
  let users = 0
  const dialDeadlineMs = Date.now() + DIAL_TIMEOUT_MS
  const deadline = setTimeout(() => close('CONNECTION_TIMEOUT'), DIAL_TIMEOUT_MS)
  const ready = new Promise<Connection>((resolve, reject) => {
    fail = reject
    dispose = openRemoteControl({
      binding,
      saveTokens,
      role: 'client',
      diagnose,
      dialDeadlineMs,
      socket: controlSocket,
      rtc: createRemoteRtc,
      onClose: close,
      onLink(link) {
        if (stopped || current) {
          return link.close()
        }
        clearTimeout(deadline)
        // Control teardown reports the server's close code after releasing the link.
        const streams = createRemoteStreams(link, () =>
          queueMicrotask(() => close('CONNECTION_FAILED'))
        )
        current = { streams, path: link.path }
        resolve(current)
      }
    })
  })
  function close(reason: string) {
    if (stopped) {
      return
    }
    stopped = true
    clearTimeout(deadline)
    clients.delete(id)
    if (
      reason === 'CONNECTION_REPLACED' ||
      reason === 'DEVICE_REVOKED' ||
      reason === 'AUTH_INVALID'
    ) {
      terminal.set(id, reason)
    }
    fail(new Error(reason))
    current?.streams.close()
    dispose?.()
  }
  return {
    binding,
    close,
    open(signal: AbortSignal, onPath: (path: RemotePath) => void) {
      users++
      return new Promise<RemoteStream>((resolve, reject) => {
        let released = false
        let stream: RemoteStream | undefined
        function release() {
          if (released) {
            return
          }
          released = true
          signal.removeEventListener('abort', cancel)
          if (--users === 0) {
            queueMicrotask(() => {
              if (users === 0) {
                close('CONNECTION_CLOSED')
              }
            })
          }
        }
        function cancel() {
          release()
          stream?.close()
          reject(new Error('CONNECTION_CANCELLED'))
        }
        signal.addEventListener('abort', cancel, { once: true })
        void ready
          .then(({ streams, path }) => {
            if (released) {
              return
            }
            onPath(path)
            if (released) {
              return
            }
            const channel = streams.open()
            stream = {
              send: channel.send,
              close: channel.close,
              onData: channel.onData,
              onClose: channel.onClose
            }
            const result = stream
            channel.onData = (data) => result.onData(data)
            channel.onClose = () => {
              release()
              result.onClose()
            }
            resolve(result)
          })
          .catch((error: unknown) => {
            release()
            reject(error)
          })
      })
    }
  }
}

export async function openRemoteStream(
  binding: RemoteBinding,
  saveTokens: SaveTokens,
  onPath: (path: RemotePath) => void,
  signal: AbortSignal,
  diagnose?: RemoteDiagnostics
): Promise<RemoteStream> {
  if (signal.aborted) {
    throw new Error('CONNECTION_CANCELLED')
  }
  const id = binding.local.deviceId
  const reason = terminal.get(id)
  if (reason) {
    throw new Error(reason)
  }
  let client = clients.get(id)
  if (client) {
    const pinned = client.binding
    if (
      pinned.server !== binding.server ||
      pinned.peer.deviceId !== binding.peer.deviceId ||
      pinned.peer.identityKey !== binding.peer.identityKey ||
      pinned.local.identityKey !== binding.local.identityKey
    ) {
      throw new Error('PEER_IDENTITY_MISMATCH')
    }
  } else {
    client = dial(binding, saveTokens, diagnose)
    clients.set(id, client)
  }
  return client.open(signal, onPath)
}

export function closeRemoteClient(localDeviceId: string): void {
  terminal.delete(localDeviceId)
  clients.get(localDeviceId)?.close('CONNECTION_CLOSED')
}
