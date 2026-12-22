import { once } from 'node:events'
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import nacl from 'tweetnacl'
import { expect, it, onTestFinished, vi } from 'vitest'
import { WebSocketServer } from 'ws'
import type { RemoteStream } from '../../shared/remote-runtime/remote-link/contract'
import { newIdentity } from '../../shared/remote-runtime/remote-link/pairing-wire'
import {
  encodeFrame,
  initialLimits
} from '../../shared/remote-runtime/remote-link/control-protocol'
import type { SecretStore } from '../../shared/secure-storage/secret-store'
import { MobileSocketWiring } from '../runtime/rpc/mobile/mobile-socket-wiring'
import { WebSocketTransport } from '../runtime/rpc/transports/websocket/ws-transport'
import { DeviceRegistry } from '../runtime/rpc/server/pairing/device-registry'
import { loadOrCreateE2EEKeypair } from '../runtime/rpc/server/pairing/e2ee-keypair'
import { SimulatedMobileE2EEV2Peer } from '../runtime/mobile-cloud-relay/testing/simulated-mobile-e2ee-v2-peer'
import { createMobileDeviceAuthResolvers } from '../runtime/rpc/mobile/mobile-device-auth-resolvers'
import { createRemoteHost } from './host'
import { bridgeMobileStream } from './sockets'
import { remoteHostStorage } from './storage'

async function desktop() {
  const directory = mkdtempSync(join(tmpdir(), 'karas-remote-'))
  const registry = new DeviceRegistry(directory)
  const key = loadOrCreateE2EEKeypair(directory)
  const transport = new WebSocketTransport({ host: '127.0.0.1', port: 0 })
  const wiring = new MobileSocketWiring({
    deviceRegistry: registry,
    e2eeKeypair: key,
    onText: vi.fn(),
    onClose: vi.fn(),
    onBinary: vi.fn()
  })
  wiring.attachTransport(transport, (socket) => transport.peerSourceOf(socket))
  onTestFinished(async () => {
    wiring.dispose()
    await transport.stop()
    rmSync(directory, { recursive: true, force: true })
  })
  await transport.start()
  const rpc = {
    getDeviceRegistry: () => registry,
    getMobileSocketWiring: () => wiring,
    getWebSocketEndpoint: () => `ws://127.0.0.1:${transport.resolvedPort}`,
    getBoundWebSocketHost: () => transport.resolvedHost,
    getNetworkExposureBindHost: () => '127.0.0.1',
    ensureNetworkExposure: vi.fn<() => Promise<void>>(),
    createMobilePairingOffer: vi.fn<() => never>(),
    createPairingOffer: vi.fn<() => never>(),
    discardPendingMobilePairingDevice(id: string) {
      if (registry.getDevice(id)?.lastSeenAt === 0) {
        registry.removeDevice(id)
      }
    }
  }
  const phone = registry.addDevice('Phone', 'mobile')
  return { directory, rpc, registry, key, phone }
}

it('carries direct E2EE over the fixed loopback port and refuses other phone and runtime credentials', async () => {
  const { rpc, registry, key, phone } = await desktop()
  const port = new URL(rpc.getWebSocketEndpoint()).port
  const runtime = registry.addDevice('Desktop', 'runtime')
  const other = registry.addDevice('Other', 'mobile')
  async function authenticate(deviceToken: string) {
    const peer = new SimulatedMobileE2EEV2Peer(nacl.box.keyPair(), key.publicKey, null)
    const result = Promise.withResolvers<string | null>()
    let ready = false
    const stream: RemoteStream = {
      send(packet) {
        if (typeof packet !== 'string') {
          throw new Error('Expected text')
        }
        if (!ready) {
          ready = peer.acceptReady(JSON.parse(packet))
          if (!ready) {
            throw new Error('Host key mismatch')
          }
          stream.onData(
            peer.sealText(
              JSON.stringify({
                type: 'e2ee_auth',
                v: 2,
                transcriptHashB64: peer.transcriptHashB64,
                deviceToken
              })
            )
          )
          return
        }
        result.resolve(peer.openText(packet))
      },
      close: () => result.resolve(null),
      onData: vi.fn(),
      onClose: vi.fn()
    }
    // Even an endpoint with a different hostname cannot redirect the bridge.
    bridgeMobileStream(stream, `ws://unreachable.invalid:${port}`, phone.deviceId)
    stream.onData(JSON.stringify(peer.hello))
    try {
      const response = await result.promise
      expect(ready).toBe(true)
      return response
    } finally {
      stream.onClose()
    }
  }
  expect(await authenticate(phone.token)).toContain('e2ee_authenticated')
  expect(await authenticate(runtime.token)).toContain('unauthorized')
  expect(await authenticate(other.token)).toContain('unauthorized')
  expect(registry.getDevice(runtime.deviceId)?.lastSeenAt).toBe(0)
  expect(registry.validateToken(runtime.token)?.deviceId).toBe(runtime.deviceId)
})

it('keeps a combined ticket unusable on LAN until approval and refuses activation after revocation', async () => {
  const { registry, phone } = await desktop()
  const credential = Buffer.from(nacl.randomBytes(24)).toString('hex')
  expect(registry.validateToken(credential)).toBeNull()
  expect(registry.activateRemoteMobileTicket(phone.deviceId, credential)).toBe(true)
  expect(registry.validateToken(credential)?.deviceId).toBe(phone.deviceId)
  expect(registry.validateToken(phone.token)).toBeNull()
  registry.removeDevice(phone.deviceId)
  expect(registry.activateRemoteMobileTicket(phone.deviceId, credential)).toBe(false)
})

it('admits only the bound mobile key lineage, leaving direct key sign-in unchanged', async () => {
  const { registry, phone } = await desktop()
  const runtime = registry.addDevice('Desktop', 'runtime')
  const fork = (id: string) =>
    registry.forkDeviceKey(
      id,
      Buffer.from(nacl.sign.keyPair().publicKey).toString('base64'),
      'Device'
    )
  const allowed = fork(phone.deviceId)
  const denied = fork(runtime.deviceId)
  const stores = { registry, shares: undefined }
  const bound = createMobileDeviceAuthResolvers(stores, {
    transport: 'direct',
    remoteMobileDeviceId: phone.deviceId
  })
  const direct = createMobileDeviceAuthResolvers(stores, { transport: 'direct' })
  expect(bound.resolveAuthenticatedDeviceKey(allowed.deviceId).kind).toBe('found')
  expect(bound.resolveAuthenticatedDeviceKey(denied.deviceId).kind).toBe('refused')
  expect(direct.resolveAuthenticatedDeviceKey(denied.deviceId).kind).toBe('found')
})

it('keeps the desktop responsive and issues no ticket when keychain approval stalls', async () => {
  const { rpc, directory } = await desktop()
  const secrets = keychain()
  const approval = Promise.withResolvers<boolean>()
  const storage = remoteHostStorage(join(directory, 'remote.enc'), {
    ...secrets,
    describeSealing: () => {
      throw new Error('Unexpected synchronous keychain access')
    },
    asyncProtection: {
      isProtectedAsync: () => approval.promise,
      sealAsync: async (text) => secrets.encryptString(text),
      unsealAsync: async (cipher) => secrets.decryptString(cipher)
    }
  })
  const host = createRemoteHost(rpc, storage)
  onTestFinished(host.stop)
  await host.command({ type: 'status' })
  vi.useFakeTimers()
  try {
    const start = () => host.command({ type: 'start', server: 'https://example.test' })
    const first = start()
    await vi.advanceTimersByTimeAsync(10_000)
    expect(await first).toMatchObject({ state: 'error', error: 'storage' })
    const second = start()
    await host.command({ type: 'cancel' })
    approval.resolve(true)
    expect(await second).toMatchObject({ state: 'idle' })
  } finally {
    vi.useRealTimers()
  }
})
function keychain(): SecretStore {
  const key = nacl.randomBytes(nacl.secretbox.keyLength)
  return {
    isEncryptionAvailable: () => true,
    describeProtectionGap: () => null,
    describeSealing: () => ({ kind: 'os-keychain' }),
    encryptString(text) {
      const nonce = nacl.randomBytes(nacl.secretbox.nonceLength)
      return Buffer.concat([nonce, nacl.secretbox(Buffer.from(text), nonce, key)])
    },
    decryptString(cipher) {
      const size = nacl.secretbox.nonceLength
      const bytes = nacl.secretbox.open(cipher.subarray(size), cipher.subarray(0, size), key)
      if (!bytes) {
        throw new Error('Invalid ciphertext')
      }
      return Buffer.from(bytes).toString('utf8')
    }
  }
}

it.each([
  'disconnect',
  'revoke',
  'takeover',
  'repeated access expiry',
  'refresh outage',
  'refresh empty',
  'refresh html',
  'refresh unrelated',
  'refresh denied',
  'refresh revoked'
] as const)('restores sealed credentials and clears only remote access on %s', async (action) => {
  const { directory, rpc, registry, phone } = await desktop()
  registry.updateLastSeen(phone.deviceId)
  const rotated = {
    accessToken: crypto.randomUUID(),
    refreshToken: crypto.randomUUID(),
    accessTokenExpiresAt: Date.now() + 120000,
    refreshTokenExpiresAt: Date.now() + 600000
  }
  const refusal = action === 'refresh denied' || action === 'refresh revoked'
  const failure = refusal
    ? Response.json(
        {
          error: {
            code: action === 'refresh denied' ? 'AUTH_INVALID' : 'DEVICE_REVOKED',
            message: 'Denied',
            requestId: crypto.randomUUID(),
            retryable: false
          }
        },
        { status: 401 }
      )
    : action === 'refresh empty'
      ? new Response(null, { status: 403 })
      : action === 'refresh html'
        ? new Response('<html>Bad gateway</html>', { status: 502 })
        : action === 'refresh unrelated'
          ? Response.json({ error: { code: 'AUTH_INVALID' } }, { status: 401 })
          : new Response(null, { status: 503 })
  const repeatedExpiry = action === 'repeated access expiry'
  const refresh = vi.fn<() => Promise<Response>>()
  if (!repeatedExpiry) {
    refresh.mockResolvedValueOnce(failure)
  }
  refresh.mockResolvedValueOnce(Response.json(rotated))
  const bearers: (string | null)[] = []
  const reconnect = repeatedExpiry ? Promise.withResolvers<void>() : undefined
  const fetcher = vi.spyOn(globalThis, 'fetch').mockImplementation(async (url, init) => {
    if (String(url).endsWith('/api/v1/auth/refresh')) {
      return refresh()
    }
    if (reconnect && String(url).endsWith('/api/v1/routing/host')) {
      bearers.push(new Headers(init?.headers).get('Authorization'))
      if (bearers.length <= 2) {
        return Response.json(
          {
            error: {
              code: 'TOKEN_EXPIRED',
              message: 'Expired',
              requestId: crypto.randomUUID(),
              retryable: false
            }
          },
          { status: 401 }
        )
      }
      await reconnect.promise
    }
    return new Response(null, { status: 404 })
  })
  const jitter = vi.spyOn(Math, 'random').mockReturnValue(0.01)
  onTestFinished(() => {
    fetcher.mockRestore()
    jitter.mockRestore()
  })
  const listener = new WebSocketServer({ host: '127.0.0.1', port: 0 })
  onTestFinished(() => {
    for (const client of listener.clients) {
      client.terminate()
    }
    listener.close()
  })
  await once(listener, 'listening')
  const address = listener.address()
  if (!address || typeof address === 'string') {
    throw new Error('Missing control port')
  }
  const server = `http://127.0.0.1:${address.port}`
  const filename = join(directory, 'remote.enc')
  const secrets = keychain()
  const storage = remoteHostStorage(filename, secrets)
  const cleared = vi.spyOn(storage, 'clear')
  const saved = {
    deviceId: phone.deviceId,
    binding: {
      server,
      local: newIdentity(),
      peer: newIdentity(),
      tokens: {
        accessToken: 'test-access',
        refreshToken: 'test-refresh',
        accessTokenExpiresAt: Date.now() + 120000,
        refreshTokenExpiresAt: Date.now() + 600000
      }
    }
  }
  const weak = remoteHostStorage(filename, {
    ...secrets,
    describeSealing: () => ({ kind: 'none', reason: 'basic_text' })
  })
  await expect(weak.save(saved)).rejects.toThrow()
  expect(existsSync(filename)).toBe(false)
  await storage.save(saved)
  expect(readFileSync(filename).includes(saved.binding.local.privateKey)).toBe(false)
  const host = createRemoteHost(rpc, storage)
  onTestFinished(host.stop)
  registry.setOnPairedDevicesChanged(() => queueMicrotask(host.devicesChanged))
  listener.on('connection', (socket) => {
    socket.once('message', (data) => {
      if (action.startsWith('refresh') && !data.toString().includes(rotated.accessToken)) {
        socket.send(encodeFrame('error', { code: 'TOKEN_EXPIRED' }, initialLimits))
        return
      }
      socket.send(
        encodeFrame(
          'hello.ack',
          {
            ...initialLimits,
            protocol: 1,
            serverVersion: '1',
            connectionSessionId: 'test',
            heartbeatIntervalMs: 30000
          },
          initialLimits
        )
      )
    })
  })
  const status = () => host.command({ type: 'status' })
  if (reconnect) {
    // Pause the next discovery before it can return the legacy route.
    await vi.waitFor(() => expect(bearers).toHaveLength(3), { timeout: 3500 })
    expect(cleared).not.toHaveBeenCalled()
    expect(await status()).toMatchObject({ state: 'connecting' })
    expect((await storage.load())?.binding.tokens).toEqual(rotated)
    expect(bearers).toEqual([
      `Bearer ${saved.binding.tokens.accessToken}`,
      `Bearer ${rotated.accessToken}`,
      `Bearer ${rotated.accessToken}`
    ])
    expect(refresh).toHaveBeenCalledOnce()
    reconnect.resolve()
  }
  if (refusal) {
    await vi.waitFor(async () =>
      expect(await status()).toMatchObject({ state: 'error', error: 'disconnected' })
    )
    await vi.waitFor(() => expect(existsSync(filename)).toBe(false))
    expect(refresh).toHaveBeenCalledTimes(1)
    expect(cleared).toHaveBeenCalledOnce()
    return
  }
  await vi.waitFor(async () => expect(await status()).toEqual({ state: 'online', server }), {
    timeout: 3500
  })
  if (action.startsWith('refresh') || repeatedExpiry) {
    expect(cleared).not.toHaveBeenCalled()
    expect(refresh).toHaveBeenCalledTimes(repeatedExpiry ? 1 : 2)
    expect((await storage.load())?.binding.tokens).toEqual(rotated)
  }
  await expect(host.command({ type: 'disconnect', deviceId: phone.deviceId })).rejects.toThrow()
  if (action === 'takeover') {
    for (const socket of listener.clients) {
      socket.close(4003)
    }
  } else if (action === 'revoke') {
    registry.removeDevice(phone.deviceId)
  } else {
    await host.command({ type: 'disconnect' })
  }
  await vi.waitFor(() => expect(existsSync(filename)).toBe(false))
  expect((await status()).state).toBe(
    action === 'revoke' || action === 'takeover' ? 'error' : 'idle'
  )
  expect(registry.validateToken(phone.token) !== null).toBe(action !== 'revoke')
})
