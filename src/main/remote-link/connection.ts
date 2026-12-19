import { openRemoteControl } from '../../shared/remote-runtime/remote-link/control'
import { recoveryDiagnostics } from '../../shared/remote-runtime/remote-link/diagnostics'
import { startSpan } from '../observability/tracer'
import { acceptRemoteStreams } from '../../shared/remote-runtime/remote-link/streams'
import type { RemotePath } from '../../shared/remote-runtime/remote-link/contract'
import type { RemoteHostStorage, SavedRemoteHost } from './storage'
import { createRemoteRtc } from './rtc'
import { bridgeMobileStream, DesktopControlSocket } from './sockets'

type ConnectionEvents = {
  endpoint(): string | null
  changed(state: 'connecting' | 'online' | 'connected', path?: RemotePath): void
  failed(reason: 'disconnected' | 'storage'): void
}

const terminalErrors = [
  'DEVICE_REVOKED',
  'CONNECTION_REPLACED',
  'AUTH_INVALID',
  'MEMBERSHIP_REQUIRED',
  'UNSUPPORTED_VERSION'
]

export function connectRemoteHost(
  saved: SavedRemoteHost,
  storage: RemoteHostStorage,
  events: ConnectionEvents
): () => void {
  let stopped = false
  let retry: ReturnType<typeof setTimeout> | undefined
  let backoff = 1000
  let dispose: (() => void) | undefined
  let closeStreams: (() => void) | undefined
  const diagnose = recoveryDiagnostics(({ event, ...attributes }) => {
    startSpan(`remote.${event}`, { attributes }).end()
  })

  function listen(): void {
    if (saved.binding.tokens.refreshTokenExpiresAt <= Date.now()) {
      events.failed('disconnected')
      return
    }
    events.changed('connecting')
    dispose = openRemoteControl({
      role: 'host',
      diagnose,
      binding: saved.binding,
      socket: (url) => new DesktopControlSocket(url),
      rtc: createRemoteRtc,
      async saveTokens(tokens) {
        if (stopped) {
          throw new Error('Remote host stopped')
        }
        const next = { ...saved, binding: { ...saved.binding, tokens } }
        try {
          await storage.save(next)
        } catch (error) {
          if (!stopped) {
            events.failed('storage')
          }
          throw error
        }
        saved = next
      },
      onReady() {
        backoff = 1000
        events.changed('online')
      },
      onLink(link) {
        closeStreams?.()
        events.changed('connected', link.path)
        closeStreams = acceptRemoteStreams(
          link,
          (stream) => {
            bridgeMobileStream(stream, events.endpoint(), saved.deviceId)
          },
          () => {
            closeStreams = undefined
            if (!stopped) {
              events.changed('online')
            }
          }
        )
      },
      onClose(reason) {
        closeStreams?.()
        if (stopped) {
          return
        }
        if (terminalErrors.includes(reason)) {
          events.failed('disconnected')
          return
        }
        events.changed('connecting')
        diagnose({ event: 'retry', delayMs: backoff })
        retry = setTimeout(listen, backoff)
        backoff = Math.min(30_000, backoff * 2)
      }
    })
  }
  listen()
  return () => {
    stopped = true
    clearTimeout(retry)
    closeStreams?.()
    dispose?.()
  }
}
