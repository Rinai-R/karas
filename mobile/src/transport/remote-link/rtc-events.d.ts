// react-native-webrtc ships this declaration under src but omits it from lib/typescript.
declare module '*./vendor/event-target-shim' {
  export { Event, EventTarget } from 'react-native-webrtc/src/vendor/event-target-shim'
}
