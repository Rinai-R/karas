import type { Translate } from '../i18n/mobile-i18n'

function isInstallUrl(data: string): boolean {
  try {
    const url = new URL(data.trim())
    const path = url.pathname.replace(/\/$/, '')
    return (
      url.origin === 'https://github.com' &&
      (path === '/Rinai-R/karas/blob/main/mobile/README.md' ||
        path === '/Rinai-R/karas/releases' ||
        /^\/Rinai-R\/karas\/releases\/download\/android-v[^/]+\/[^/]+\.apk$/.test(path))
    )
  } catch {
    return false
  }
}

export function getPairingScanErrorMessage(data: string, t: Translate): string {
  return isInstallUrl(data)
    ? t(
        'app.pairScan.downloadCodeScanned',
        'That’s the download code. Scan the pairing code in Settings → Mobile on your computer.'
      )
    : t('app.pairScan.invalidQrCode', 'Not a valid Karas QR code')
}
