import type { RemoteRtcFactory } from '../../../../src/shared/remote-runtime/remote-link/contract'
import { peerState } from '../../../../src/shared/remote-runtime/remote-link/diagnostics'
import {
  attachRtcPeer,
  rtcConfiguration
} from '../../../../src/shared/remote-runtime/remote-link/rtc-peer'

export const createRemoteRtc: RemoteRtcFactory = (options) => {
  const peer = new RTCPeerConnection(rtcConfiguration(options))
  const { diagnose } = options
  if (diagnose) {
    let observed: RTCDtlsTransport | undefined
    peer.addEventListener('signalingstatechange', () => {
      const dtls = peer.sctp?.transport
      if (dtls && dtls !== observed) {
        observed = dtls
        const report = () => diagnose({ event: 'dtls', state: peerState(dtls.state) })
        report()
        dtls.addEventListener('statechange', report)
      }
    })
  }
  return attachRtcPeer<RTCDataChannel>(options, peer, (channel, data) => {
    const { buffer, byteOffset, byteLength } = data
    channel.send(
      buffer instanceof ArrayBuffer
        ? new Uint8Array(buffer, byteOffset, byteLength)
        : Uint8Array.from(data)
    )
  })
}
