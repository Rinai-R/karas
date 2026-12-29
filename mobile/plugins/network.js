const { withAndroidManifest, withInfoPlist } = require('expo/config-plugins')

// A computer on the same network is connected to without TLS, as it has no certificate. What goes
// over it is encrypted by the app itself. Relays are only taken with TLS, see `link/server.ts`.
module.exports = (config) => {
  config = withAndroidManifest(config, (android) => {
    android.modResults.manifest.application[0].$['android:usesCleartextTraffic'] = 'true'
    return android
  })
  return withInfoPlist(config, (ios) => {
    ios.modResults.NSAppTransportSecurity = { NSAllowsLocalNetworking: true }
    ios.modResults.NSLocalNetworkUsageDescription =
      'Karas connects to your computer directly when both are on the same network.'
    return ios
  })
}
