import { describe, expect, it } from 'vitest'
import { decodePairingOffer, encodePairingOffer, parsePairingCodeDetailed } from './pairing'

const host = { deviceId: 'host-a', identityKey: 'A'.repeat(43) }
const offer = {
  v: 2 as const,
  scope: 'mobile' as const,
  endpoint: 'ws://192.168.1.4:6768',
  publicKeyB64: `${'A'.repeat(43)}=`,
  deviceToken: 'unredeemed',
  pairedDeviceId: 'mobile-a'
}

function invite() {
  return {
    server: 'https://relay.example.org',
    host,
    ticket: `${'B'.repeat(42)}A`,
    expiresAt: Date.now() + 60_000
  }
}

function input(remote: unknown, patch: object = {}) {
  return Buffer.from(JSON.stringify({ ...offer, remote, ...patch })).toString('base64url')
}

describe('Remote mobile invitations', () => {
  it('keeps the pinned remote host and the offline LAN path together in one QR code', () => {
    const remote = invite()
    expect(decodePairingOffer(encodePairingOffer({ ...offer, remote }))).toEqual({
      ...offer,
      remote
    })
    expect(decodePairingOffer(encodePairingOffer(offer))).toEqual(offer)
  })

  it('rejects an expired remote offer instead of silently redeeming its direct token', () => {
    expect(parsePairingCodeDetailed(input({ ...invite(), expiresAt: Date.now() - 1 }))).toEqual({
      ok: false,
      reason: 'expired-link'
    })
  })

  it.each([
    'http://example.org',
    'https://user@relay.example.org',
    'https://relay.example.org/path',
    'https://relay.example.org?token=x',
    'https://relay.example.org#x'
  ])('rejects unsafe relay origin %s', (server) => {
    expect(parsePairingCodeDetailed(input({ ...invite(), server })).ok).toBe(false)
  })

  it('rejects malformed pins, unbounded tickets and runtime-scoped credentials', () => {
    expect(
      parsePairingCodeDetailed(input({ ...invite(), host: { ...host, identityKey: 'x' } })).ok
    ).toBe(false)
    expect(
      parsePairingCodeDetailed(input({ ...invite(), expiresAt: Date.now() + 60 * 60_000 })).ok
    ).toBe(false)
    expect(parsePairingCodeDetailed(input({ ...invite(), ticket: 'bad' })).ok).toBe(false)
    expect(parsePairingCodeDetailed(input(invite(), { scope: 'runtime' })).ok).toBe(false)
  })
})
