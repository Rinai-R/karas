import type { RTCPeerConnection } from 'react-native-webrtc'
import type { RemoteRtcFactory } from '../../../../src/shared/remote-runtime/remote-link/contract'
import { peerState } from '../../../../src/shared/remote-runtime/remote-link/diagnostics'
import {
  attachRtcPeer,
  rtcConfiguration
} from '../../../../src/shared/remote-runtime/remote-link/rtc-peer'

export const createRemoteRtc: RemoteRtcFactory = (options) => {
  // Loading this module registers native listeners. Only do that on an actual RTC dial.
  const nativeRtc: { RTCPeerConnection: typeof RTCPeerConnection } = require('react-native-webrtc')
  const peer = new nativeRtc.RTCPeerConnection(rtcConfiguration(options))
  // The native bridge exposes DTLS through transport stats, without a DTLS state listener.
  const { diagnose } = options
  if (diagnose) {
    let last: string | undefined
    let revision = 0
    peer.addEventListener('connectionstatechange', () => {
      const current = ++revision
      if (peer.connectionState === 'closed') {
        return
      }
      void peer.getStats().then(
        (report: Map<unknown, unknown>) => {
          if (current !== revision) {
            return
          }
          for (const row of report.values()) {
            if (
              row &&
              typeof row === 'object' &&
              'type' in row &&
              row.type === 'transport' &&
              'dtlsState' in row
            ) {
              const state = peerState(row.dtlsState)
              if (last !== state) {
                last = state
                diagnose({ event: 'dtls', state })
              }
            }
          }
        },
        () => {
          // Native stats can disappear before the final connection state arrives.
        }
      )
    })
  }
  return attachRtcPeer(options, peer, (channel, data) => channel.send(data))
}
