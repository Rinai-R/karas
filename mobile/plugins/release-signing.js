const { withAppBuildGradle } = require('expo/config-plugins')

// Expo signs releases with a key everybody has. With KARAS_ANDROID_KEYSTORE set, this signs them
// with ours. Android only installs an update that is signed with the key of what it replaces.
const CONFIG = `
        release {
            storeFile file(System.getenv('KARAS_ANDROID_KEYSTORE') ?: 'debug.keystore')
            storePassword System.getenv('KARAS_ANDROID_KEYSTORE_PASSWORD') ?: 'android'
            keyAlias System.getenv('KARAS_ANDROID_KEYSTORE') ? 'karas' : 'androiddebugkey'
            keyPassword System.getenv('KARAS_ANDROID_KEYSTORE_PASSWORD') ?: 'android'
        }`

module.exports = (config) =>
  withAppBuildGradle(config, (gradle) => {
    const before = gradle.modResults.contents
    const after = before
      .replace('    signingConfigs {', `    signingConfigs {${CONFIG}`)
      .replace(/(buildTypes \{[\s\S]*?release \{[\s\S]*?signingConfig signingConfigs\.)debug/, '$1release')
    if (after.split('signingConfigs.release').length !== 2 || !after.includes(CONFIG)) {
      throw new Error("Expo's build.gradle has changed, so releases wouldn't be signed with our key")
    }
    gradle.modResults.contents = after
    return gradle
  })
