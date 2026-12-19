import { RTCPeerConnection } from 'werift'
import type { RemoteRtcFactory } from '../../shared/remote-runtime/remote-link/contract'
import { attachRtcPeer, rtcConfiguration } from '../../shared/remote-runtime/remote-link/rtc-peer'

export const createRemoteRtc: RemoteRtcFactory = (options) =>
  attachWeriftPeer(options, new RTCPeerConnection(rtcConfiguration(options)))

export function attachWeriftPeer(
  options: Parameters<RemoteRtcFactory>[0],
  peer: RTCPeerConnection
): ReturnType<RemoteRtcFactory> {
  return attachRtcPeer(
    options,
    peer,
    (channel, data) => channel.send(Buffer.from(data.buffer, data.byteOffset, data.byteLength)),
    () => {
      const { diagnose } = options
      if (diagnose) {
        for (const dtls of peer.dtlsTransports) {
          diagnose({ event: 'dtls', state: dtls.state })
          dtls.onStateChange.subscribe((state) => diagnose({ event: 'dtls', state }))
        }
      }
      for (const { connection } of peer.iceTransports) {
        if (diagnose && connection.turnServer) {
          // Every send can retry ChannelBind and then fall back to CreatePermission.
          const lastFailure = new Map<string, number>()
          connection.options.onTurnEvent = (state, lifetimeSeconds) => {
            if (state === 'allocated' || state === 'refreshed') {
              lastFailure.delete('failed')
              diagnose({ event: 'turn', state, lifetimeSeconds })
              return
            }
            const now = Date.now()
            const previous = lastFailure.get(state)
            if (previous === undefined || now - previous >= 30_000) {
              lastFailure.set(state, now)
              diagnose({ event: 'turn', state })
            }
          }
        }
        // werift installs a public STUN fallback even for an empty server list.
        if (!connection.options.stunServer) {
          connection.stunServer = undefined
        }
        // Without usable credentials werift would gather host addresses in relay mode.
        if (
          options.mode === 'turn' &&
          (!connection.turnServer ||
            !connection.options.turnUsername ||
            !connection.options.turnPassword)
        ) {
          diagnose?.({ event: 'turn', state: 'failed' })
          throw new Error('Missing TURN credentials')
        }
      }
    }
  )
}
