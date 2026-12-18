import type { RemoteRtcFactory } from '../../../../src/shared/remote-runtime/remote-link/contract'
import {
  attachRtcPeer,
  rtcConfiguration
} from '../../../../src/shared/remote-runtime/remote-link/rtc-peer'

export const createRemoteRtc: RemoteRtcFactory = (options) => {
  const peer = new RTCPeerConnection(rtcConfiguration(options))
  return attachRtcPeer<RTCDataChannel>(options, peer, (channel, data) => {
    const { buffer, byteOffset, byteLength } = data
    channel.send(
      buffer instanceof ArrayBuffer
        ? new Uint8Array(buffer, byteOffset, byteLength)
        : Uint8Array.from(data)
    )
  })
}
