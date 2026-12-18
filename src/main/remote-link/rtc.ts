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
      for (const { connection } of peer.iceTransports) {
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
          throw new Error('Missing TURN credentials')
        }
      }
    }
  )
}
