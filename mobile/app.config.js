// Android tells versions apart by a number that has to grow.
module.exports = ({ config }) => {
  const [major, minor, patch] = config.version.split('.').map(Number)
  const versionCode = major * 10000 + minor * 100 + patch
  return { ...config, android: { ...config.android, versionCode } }
}
