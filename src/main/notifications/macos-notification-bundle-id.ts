const MACOS_PACKAGED_BUNDLE_ID = 'dev.karas.desktop'

// Dev launches run a rebranded Electron.app whose bundle ID the launcher exports.
export function getMacosNotificationBundleId(): string {
  return process.env.KARAS_DEV_MACOS_BUNDLE_ID ?? MACOS_PACKAGED_BUNDLE_ID
}
