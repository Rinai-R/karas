import { once } from 'node:events'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import nacl from 'tweetnacl'
import { expect, it, onTestFinished, vi } from 'vitest'
import { WebSocket } from 'ws'
import type { DesktopPairingConnectionSource } from '../../../../shared/remote-runtime/pairing/desktop-pairing-notification'
import { encodeDeviceProofMessage } from '../../../../shared/remote-runtime/pairing/device-key-proof'
import { MOBILE_LINK_PROTOCOL } from '../../../remote-link/protocol'
import { SimulatedMobileE2EEV2Peer } from '../../mobile-cloud-relay/testing/simulated-mobile-e2ee-v2-peer'
import { createMobileDeviceAuthResolvers } from '../mobile/mobile-device-auth-resolvers'
import { MobileSocketWiring } from '../mobile/mobile-socket-wiring'
import { WebSocketTransport } from '../transports/websocket/ws-transport'
import { DeviceRegistry } from './pairing/device-registry'
import { loadOrCreateE2EEKeypair } from './pairing/e2ee-keypair'
import { desktopPairingSource } from './runtime-rpc-socket-pairing-context'

async function desktop() {
  const userDataPath = mkdtempSync(join(tmpdir(), 'karas-phone-source-'))
  const registry = new DeviceRegistry(userDataPath)
  const keypair = loadOrCreateE2EEKeypair(userDataPath)
  const server = new WebSocketTransport({ host: '127.0.0.1', port: 0 })
  const sources: DesktopPairingConnectionSource[] = []
  const wiring = new MobileSocketWiring({
    deviceRegistry: registry,
    e2eeKeypair: keypair,
    onClose: vi.fn(),
    onText: vi.fn(),
    onBinary: vi.fn(),
    onReady(socket, firstPairedDevice) {
      if (firstPairedDevice) {
        sources.push(desktopPairingSource(socket.transport))
      }
    }
  })
  wiring.attachTransport(server, (socket) => server.peerSourceOf(socket))
  const sockets: WebSocket[] = []
  onTestFinished(async () => {
    for (const socket of sockets) {
      socket.terminate()
    }
    wiring.dispose()
    await server.stop()
    registry.flushPendingLastSeen()
    rmSync(userDataPath, { recursive: true, force: true })
  })
  await server.start()
  const phone = registry.addDevice('Phone', 'mobile')
  const token = Buffer.from(nacl.randomBytes(24)).toString('hex')
  expect(registry.activateRemoteMobileTicket(phone.deviceId, token)).toBe(true)

  async function signIn(
    credentials: (
      hash: string
    ) => { deviceToken: string } | { deviceId: string; deviceProofB64: string },
    bridgeId?: string
  ) {
    const socket = new WebSocket(
      `ws://127.0.0.1:${server.resolvedPort}`,
      bridgeId === undefined ? [] : [MOBILE_LINK_PROTOCOL + bridgeId]
    )
    sockets.push(socket)
    await once(socket, 'open')
    const peer = new SimulatedMobileE2EEV2Peer(nacl.box.keyPair(), keypair.publicKey, null)
    socket.send(JSON.stringify(peer.hello))
    const [ready] = await once(socket, 'message')
    expect(peer.acceptReady(JSON.parse(String(ready)))).toBe(true)
    const transcriptHashB64 = peer.transcriptHashB64
    socket.send(
      peer.sealText(
        JSON.stringify({
          type: 'e2ee_auth',
          v: 2,
          transcriptHashB64,
          ...credentials(transcriptHashB64)
        })
      )
    )
    const [reply] = await once(socket, 'message')
    expect(peer.openText(String(reply))).toContain('e2ee_authenticated')
    return socket
  }

  function fork(ticketId: string) {
    const key = nacl.sign.keyPair()
    const row = registry.forkDeviceKey(
      ticketId,
      Buffer.from(key.publicKey).toString('base64'),
      'Phone'
    )
    return {
      deviceId: row.deviceId,
      credentials(hash: string) {
        const message = encodeDeviceProofMessage('auth', Buffer.from(hash, 'base64'))
        return {
          deviceId: row.deviceId,
          deviceProofB64: Buffer.from(nacl.sign.detached(message, key.secretKey)).toString('base64')
        }
      }
    }
  }
  return { phone, token, registry, wiring, sources, signIn, fork }
}

it('attributes first pairing over the loopback bridge to an external phone', async () => {
  const { phone, token, registry, wiring, sources, signIn } = await desktop()
  await signIn(() => ({ deviceToken: token }), phone.deviceId)
  expect(wiring.hasDirectMobileConnection(phone.deviceId)).toBe(false)
  expect(sources).toEqual(['public'])
  expect(registry.getDevice(phone.deviceId)?.lastSourceClass).toBeUndefined()
})

it('keeps an unbridged first connection attributed to its actual TCP peer', async () => {
  const { phone, token, registry, wiring, sources, signIn } = await desktop()
  await signIn(() => ({ deviceToken: token }))
  expect(wiring.hasDirectMobileConnection(phone.deviceId)).toBe(true)
  expect(sources).toEqual(['loopback'])
  expect(registry.getDevice(phone.deviceId)?.lastSourceClass).toBe('loopback')
})

it('counts only direct keyed sockets for the saved ticket, even after ticket retirement', async () => {
  const { phone, token, registry, wiring, signIn, fork } = await desktop()
  await signIn(() => ({ deviceToken: token }), phone.deviceId)
  const other = registry.addDevice('Another phone', 'mobile')
  const child = fork(phone.deviceId)
  await signIn(child.credentials, phone.deviceId)
  expect(registry.validateToken(token)).toBeNull()
  expect(wiring.hasDirectMobileConnection(child.deviceId)).toBe(false)
  expect(wiring.hasDirectMobileConnection(phone.deviceId)).toBe(false)

  const direct = await signIn(child.credentials)
  expect(wiring.hasDirectMobileConnection(child.deviceId)).toBe(true)
  expect(wiring.hasDirectMobileConnection(other.deviceId)).toBe(false)
  expect(wiring.hasDirectMobileConnection(phone.deviceId)).toBe(true)
  direct.close()
  await once(direct, 'close')
  await expect.poll(() => wiring.hasDirectMobileConnection(phone.deviceId)).toBe(false)
})

it('refuses a registered key forked from a different mobile ticket on the same desktop', async () => {
  const { phone, registry, fork } = await desktop()
  const other = registry.addDevice('Another phone', 'mobile')
  const own = fork(phone.deviceId)
  const unrelated = fork(other.deviceId)
  const stores = { registry, shares: undefined }
  const bound = createMobileDeviceAuthResolvers(stores, {
    transport: 'direct',
    remoteMobileDeviceId: phone.deviceId
  })
  expect(bound.resolveAuthenticatedDeviceKey(own.deviceId).kind).toBe('found')
  expect(bound.resolveAuthenticatedDeviceKey(unrelated.deviceId).kind).toBe('refused')
  const direct = createMobileDeviceAuthResolvers(stores, { transport: 'direct' })
  expect(direct.resolveAuthenticatedDeviceKey(unrelated.deviceId).kind).toBe('found')
})
