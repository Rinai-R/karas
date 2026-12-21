import { expect, it } from 'vitest'
import { getPairingScanErrorMessage } from './pairing-scan-error-message'

const translate = (key: string): string => key

it.each([
  'blob/main/mobile/README.md',
  'releases/',
  'releases/download/android-v1.2.3/karas-android-arm64.apk'
])('distinguishes a Karas install QR from a pairing QR for %s', (path) => {
  expect(getPairingScanErrorMessage(`https://github.com/Rinai-R/karas/${path}`, translate)).toBe(
    'app.pairScan.downloadCodeScanned'
  )
  expect(getPairingScanErrorMessage(`https://github.com/other/karas/${path}`, translate)).toBe(
    'app.pairScan.invalidQrCode'
  )
})
