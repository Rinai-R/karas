import { expect, it } from 'vitest'
import { encodePairingOffer } from '../../../src/shared/remote-runtime/pairing/pairing'
import { decodePairingUrl, parsePairingCode } from './pairing'

it('opens desktop Karas QR links on mobile without losing the pinned host or LAN address', () => {
  const offer = {
    v: 2 as const,
    scope: 'mobile' as const,
    endpoint: 'ws://192.168.1.4:6768',
    publicKeyB64: `${'A'.repeat(43)}=`,
    deviceToken: 'unredeemed',
    pairedDeviceId: 'mobile-a',
    remote: {
      server: 'https://relay.example.org',
      host: { deviceId: 'host-a', identityKey: 'A'.repeat(43) },
      ticket: `${'B'.repeat(42)}A`,
      expiresAt: Date.now() + 60_000
    }
  }
  const link = encodePairingOffer(offer)
  expect(link).toMatch(/^karas:\/\/pair\?code=[\w-]+$/)
  expect(decodePairingUrl(link)).toEqual(offer)
  expect(parsePairingCode(link)).toEqual(offer)
  expect(parsePairingCode(link.split('=')[1]!)).toEqual(offer)
  expect(decodePairingUrl(link.replace('pair?', 'pairing?'))).toBeNull()
  expect(decodePairingUrl(link.replace('karas:', 'other:'))).toBeNull()
})
