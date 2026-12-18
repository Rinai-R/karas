import { expect, it } from 'vitest'
import { createNoise } from './noise'
import { newIdentity } from './pairing-wire'

function session() {
  const host = newIdentity()
  const client = newIdentity()
  const credentials = {
    server: 'https://example.org',
    tokens: {
      accessToken: 'a',
      refreshToken: 'b',
      accessTokenExpiresAt: 1,
      refreshTokenExpiresAt: 2
    }
  }
  return {
    host: { ...credentials, local: host, peer: client },
    client: { ...credentials, local: client, peer: host }
  }
}

it('binds the peer key before allowing a response, even when the claimed device ID matches', () => {
  const { host, client } = session()
  const responder = createNoise(host, 'host', 'link')
  const local = { ...newIdentity(), deviceId: client.local.deviceId }
  const sender = createNoise({ ...client, local }, 'client', 'link')
  expect(() => responder.read(sender.write())).toThrow('PEER_IDENTITY_MISMATCH')
  expect(() => responder.write()).toThrow()
})

it('rejects a handshake forwarded from another connection or delivered out of order', () => {
  const { host, client } = session()
  const receiver = createNoise(host, 'host', 'a')
  expect(() => receiver.write()).toThrow()
  expect(() => receiver.encrypt(new Uint8Array(1))).toThrow()
  expect(() => receiver.read(createNoise(client, 'client', 'b').write())).toThrow()
})

it('authenticates both directions and rejects repeated or edited ciphertext', () => {
  const { host, client } = session()
  const a = createNoise(host, 'host', 'a')
  const b = createNoise(client, 'client', 'a')
  a.read(b.write())
  b.read(a.write())
  const payload = new TextEncoder().encode('hello')
  const frame = a.encrypt(payload)
  expect(b.decrypt(frame)).toEqual(payload)
  expect(() => b.decrypt(frame)).toThrow()
  const edited = b.encrypt(payload)
  edited[0] ^= 1
  expect(() => a.decrypt(edited)).toThrow()
})
