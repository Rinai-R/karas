import type { Translate } from '../../i18n/mobile-i18n'
import type { MobileConnectionPath } from './stable-logical-rpc-client'

export function mobileConnectionPathLabel(path: MobileConnectionPath, t: Translate): string {
  if (path === 'remote') {
    return t('connection.connectionPathLabel.remote', 'Remote access')
  }
  if (path === 'p2p') {
    return t('connection.connectionPathLabel.p2p', 'Direct · P2P')
  }
  if (path === 'turn') {
    return t('connection.connectionPathLabel.turn', 'Remote · TURN')
  }
  if (path === 'remote-relay') {
    return t('connection.connectionPathLabel.encryptedRelay', 'Encrypted relay')
  }
  if (path === 'relay') {
    return 'Karas Relay'
  }
  return path === 'tailscale'
    ? t('connection.connectionPathLabel.directTailscale', 'Direct · Tailscale')
    : t('connection.connectionPathLabel.directLan', 'Direct · LAN')
}

export function mobileConnectionPathAccessibilityLabel(
  path: MobileConnectionPath,
  t: Translate
): string {
  if (path !== 'lan' && path !== 'tailscale') {
    return mobileConnectionPathLabel(path, t)
  }
  return path === 'tailscale'
    ? t('connection.connectionPathLabel.directViaTailscale', 'Direct via Tailscale')
    : t('connection.connectionPathLabel.directViaLan', 'Direct via LAN')
}
