import type { RTCPeerConnection } from 'react-native-webrtc'
import type { RemoteRtcFactory } from '../../../../src/shared/remote-runtime/remote-link/contract'
import {
  attachRtcPeer,
  rtcConfiguration
} from '../../../../src/shared/remote-runtime/remote-link/rtc-peer'

export const createRemoteRtc: RemoteRtcFactory = (options) => {
  // Loading this module registers native listeners. Only do that on an actual RTC dial.
  const nativeRtc: { RTCPeerConnection: typeof RTCPeerConnection } = require('react-native-webrtc')
  const peer = new nativeRtc.RTCPeerConnection(rtcConfiguration(options))
  return attachRtcPeer(options, peer, (channel, data) => channel.send(data))
}
