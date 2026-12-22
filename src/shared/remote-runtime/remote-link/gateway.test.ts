import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { RemoteOptions } from './contract'
import { createControlApi } from './control-api'
import { PairingAuthError } from './pairing-wire'

const now = 1_800_000_000_000
const server = 'https://account.example.test'
const apiBaseUrl = 'https://gateway.example.test:8443'
const deviceWsUrl = 'wss://gateway.example.test:8443/ws/v1/connect'
const route = { lane: 'standard', gatewayId: 'opaque', apiBaseUrl, deviceWsUrl }
const otherRoute = {
  lane: 'pro',
  apiBaseUrl: 'https://next.example.test',
  deviceWsUrl: 'wss://next.example.test/ws/v1/connect'
}
const tokens = {
  accessToken: 'a'.repeat(32),
  accessTokenExpiresAt: now + 3_600_000,
  refreshToken: 'b'.repeat(32),
  refreshTokenExpiresAt: now + 86_400_000
}
const rotated = { ...tokens, accessToken: 'c'.repeat(32), refreshToken: 'd'.repeat(32) }
const signal = new AbortController().signal
const saveTokens = vi.fn<RemoteOptions['saveTokens']>().mockResolvedValue(undefined)
const request = vi.fn<(url: string, init: RequestInit) => Promise<Response>>()
let device = 0

function start(
  role: 'client' | 'host' = 'client',
  account = server,
  localId = `local-${device}`,
  peerId = 'peer'
) {
  return createControlApi(
    {
      role,
      binding: {
        server: account,
        local: { deviceId: localId, identityKey: 'local', privateKey: 'secret' },
        peer: { deviceId: peerId, identityKey: 'peer-key' },
        tokens
      },
      saveTokens,
      socket: vi.fn(),
      onClose: vi.fn(),
      onLink: vi.fn()
    },
    signal
  )
}

beforeEach(() => {
  device++
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(now)
  saveTokens.mockClear()
  request.mockReset().mockImplementation(async () => Response.json(route))
  vi.stubGlobal('fetch', request)
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

it.each(['client', 'host'] as const)(
  'discovers the %s gateway and limits it to control and TURN',
  async (role) => {
    const peer = 'peer/1'
    const control = start(role, server, `local-${device}`, peer)
    const path = role === 'client' ? '/api/v1/routing/hosts/peer%2F1' : '/api/v1/routing/host'
    await expect(control.gateway()).resolves.toEqual({ url: deviceWsUrl, cached: false })
    expect(request).toHaveBeenCalledWith(
      `${server}${path}`,
      expect.objectContaining({
        method: 'GET',
        redirect: 'error',
        cache: 'no-store',
        credentials: 'omit',
        headers: {
          Authorization: `Bearer ${tokens.accessToken}`,
          ...(role === 'host' ? { 'X-DSH-Shared-Gateway': '1' } : {})
        }
      })
    )
    request.mockResolvedValueOnce(
      Response.json({
        deviceId: peer,
        identityKey: 'peer-key',
        membershipId: 'shared',
        role: role === 'host' ? 'client' : 'host'
      })
    )
    await expect(control.verify(signal)).resolves.toBe(true)
    const ice = [{ urls: ['turn:turn.example.test'], username: 'user', credential: 'pass' }]
    request.mockResolvedValueOnce(Response.json({ iceServers: ice }))
    await expect(control.ice('call &1', signal)).resolves.toEqual(ice)
    expect(request.mock.calls.map(([url]) => url)).toEqual([
      `${server}${path}`,
      `${server}/api/v1/devices/peer%2F1`,
      `${apiBaseUrl}/api/v1/turn/credentials?connection_id=call%20%261`
    ])
  }
)

it('shortens reconnects only after hello and does not extend the five-minute discovery deadline', async () => {
  const initial = start()
  await initial.gateway()
  await expect(start().gateway()).resolves.toEqual({ url: deviceWsUrl, cached: false })
  initial.gatewayOnline()
  vi.setSystemTime(now + 299_999)
  await expect(start().gateway()).resolves.toEqual({ url: deviceWsUrl, cached: true })
  expect(request).toHaveBeenCalledTimes(1)
  vi.setSystemTime(now + 300_000)
  request.mockResolvedValueOnce(Response.json(otherRoute))
  await expect(start().gateway()).resolves.toEqual({ url: otherRoute.deviceWsUrl, cached: false })
  vi.setSystemTime(now)
  await expect(start().gateway()).resolves.toEqual({ url: deviceWsUrl, cached: false })
})

it('isolates the cache by account server, local device and target host', async () => {
  const control = start()
  await control.gateway()
  control.gatewayOnline()
  await start('client', 'https://other.example.test').gateway()
  await start('client', server, 'another').gateway()
  await start('client', server, `local-${device}`, 'another').gateway()
  await expect(start('client', `${server}/`).gateway()).resolves.toEqual({
    url: deviceWsUrl,
    cached: true
  })
  expect(request).toHaveBeenCalledTimes(4)
})

it('keeps active TURN requests on their own socket route and ignores stale invalidations', async () => {
  const old = start()
  await old.gateway()
  const closing = start()
  await closing.gateway()
  closing.forgetGateway()
  const current = start()
  request.mockResolvedValueOnce(Response.json(otherRoute))
  await expect(current.gateway()).resolves.toEqual({ url: otherRoute.deviceWsUrl, cached: false })
  current.gatewayOnline()
  await old.ice('old', signal)
  await current.ice('new', signal)
  old.forgetGateway()
  await expect(start().gateway()).resolves.toEqual({ url: otherRoute.deviceWsUrl, cached: true })
  expect(request.mock.calls.slice(2).map(([url]) => url)).toEqual([
    `${apiBaseUrl}/api/v1/turn/credentials?connection_id=old`,
    `${otherRoute.apiBaseUrl}/api/v1/turn/credentials?connection_id=new`
  ])
})

it.each([404, 405, 501])(
  'falls back to the account for old routing status %i only',
  async (status) => {
    request.mockResolvedValueOnce(new Response('Unsupported', { status }))
    const control = start('host')
    await expect(control.gateway()).resolves.toEqual({
      url: 'wss://account.example.test/ws/v1/connect',
      cached: false
    })
    request.mockResolvedValueOnce(new Response('', { status }))
    await expect(control.ice('call', signal)).rejects.toThrow()
    expect(request.mock.calls[1]?.[0]).toBe(`${server}/api/v1/turn/credentials?connection_id=call`)
  }
)

it.each([
  { lane: 'standard' },
  { lane: 'standard', apiBaseUrl: server },
  { lane: 'standard', apiBaseUrl: server, deviceWsUrl: 'wss://account.example.test/ws/v1/connect' }
])('accepts an unassigned standard route on the original server %#', async (body) => {
  request.mockResolvedValueOnce(Response.json(body))
  await expect(start().gateway()).resolves.toHaveProperty(
    'url',
    'wss://account.example.test/ws/v1/connect'
  )
})

it('permits plaintext only on the configured loopback origin', async () => {
  const origin = 'http://127.0.0.1:8080'
  const ws = 'ws://127.0.0.1:8080/ws/v1/connect'
  const control = start('client', origin)
  request.mockResolvedValueOnce(Response.json({ ...route, apiBaseUrl: origin, deviceWsUrl: ws }))
  await expect(control.gateway()).resolves.toHaveProperty('url', ws)
  control.forgetGateway()
  request.mockResolvedValueOnce(
    Response.json({
      ...route,
      apiBaseUrl: origin.replace('8080', '8081'),
      deviceWsUrl: ws.replace('8080', '8081')
    })
  )
  await expect(control.gateway()).rejects.toThrow()
})

it.each(
  [
    null,
    [],
    {},
    { lane: 'unknown' },
    { lane: 'pro' },
    { ...otherRoute, gatewayId: 'node' },
    { ...route, gatewayId: null },
    { ...route, gatewayId: ' ' },
    { ...route, gatewayId: 9 },
    { lane: 'standard', gatewayId: 'node' },
    { lane: 'standard', apiBaseUrl },
    { lane: 'standard', deviceWsUrl },
    ...[
      'https://user@gateway.example.test',
      'https://gateway.example.test:0',
      `${apiBaseUrl}/`,
      `${apiBaseUrl}/path`,
      `${apiBaseUrl}?x`,
      `${apiBaseUrl}#x`,
      'http://127.0.0.1:8080'
    ].map((origin) => ({
      ...route,
      apiBaseUrl: origin,
      deviceWsUrl: `${origin.replace(/^http/, 'ws')}/ws/v1/connect`
    })),
    ...[
      otherRoute.deviceWsUrl,
      deviceWsUrl.replace(':8443', ''),
      deviceWsUrl.replace('wss:', 'ws:'),
      `${deviceWsUrl}/`,
      `${deviceWsUrl}?key=1`,
      `${deviceWsUrl}#fragment`
    ].map((url) => ({ ...route, deviceWsUrl: url }))
  ].map((body) => ({ body }))
)('rejects invalid discovery response %# without caching or falling back', async ({ body }) => {
  request.mockResolvedValueOnce(Response.json(body))
  await expect(start().gateway()).rejects.toThrow()
  await expect(start().gateway()).resolves.toHaveProperty('url', deviceWsUrl)
})

const refusal = {
  code: 'AUTH_INVALID',
  message: 'Invalid access',
  requestId: 'r1',
  retryable: false
}

it.each([401, 403])('rotates access at the account and retries TURN once on %i', async (status) => {
  const control = start()
  await control.gateway()
  request
    .mockResolvedValueOnce(
      Response.json({ error: { ...refusal, code: 'TOKEN_EXPIRED' } }, { status })
    )
    .mockResolvedValueOnce(Response.json(rotated))
    .mockResolvedValueOnce(Response.json({ iceServers: [{ urls: 'stun:example.test' }] }))
  await expect(control.ice('call', signal)).resolves.toEqual([{ urls: ['stun:example.test'] }])
  expect(saveTokens).toHaveBeenCalledWith(rotated)
  const turn = `${apiBaseUrl}/api/v1/turn/credentials?connection_id=call`
  expect(
    request.mock.calls
      .slice(1)
      .map(([url, init]) => [url, new Headers(init.headers).get('Authorization')])
  ).toEqual([
    [turn, `Bearer ${tokens.accessToken}`],
    [`${server}/api/v1/auth/refresh`, null],
    [turn, `Bearer ${rotated.accessToken}`]
  ])
})

it.each([401, 403])(
  'keeps the rotated pair when TURN repeats access expiry on %i',
  async (status) => {
    const control = start()
    await control.gateway()
    const expired = () =>
      Response.json({ error: { ...refusal, code: 'TOKEN_EXPIRED' } }, { status })
    request
      .mockResolvedValueOnce(expired())
      .mockResolvedValueOnce(Response.json(rotated))
      .mockResolvedValueOnce(expired())
    await expect(control.ice('call', signal)).rejects.not.toBeInstanceOf(PairingAuthError)
    expect(request).toHaveBeenCalledTimes(4)
    expect(saveTokens).toHaveBeenCalledExactlyOnceWith(rotated)
    await expect(control.token()).resolves.toBe(rotated.accessToken)
  }
)

it('stops after a confirmed access failure even with the rotated token', async () => {
  request
    .mockResolvedValueOnce(Response.json({ error: refusal }, { status: 401 }))
    .mockResolvedValueOnce(Response.json(rotated))
    .mockResolvedValueOnce(Response.json({ error: refusal }, { status: 403 }))
  await expect(start().gateway()).rejects.toBeInstanceOf(PairingAuthError)
  expect(saveTokens).toHaveBeenCalledTimes(1)
  expect(request).toHaveBeenCalledTimes(3)
})

it('propagates explicit revocation during verification without trying to refresh', async () => {
  request.mockResolvedValueOnce(
    Response.json({ error: { ...refusal, code: 'DEVICE_REVOKED' } }, { status: 403 })
  )
  const result = start().verify(signal)
  await expect(result).rejects.toBeInstanceOf(PairingAuthError)
  await expect(result).rejects.toHaveProperty('message', 'DEVICE_REVOKED')
  expect(request).toHaveBeenCalledTimes(1)
})

it.each([
  { status: 401, body: '<html>Access denied</html>' },
  { status: 403, body: '' },
  { status: 401, body: JSON.stringify({ error: { code: 'AUTH_INVALID' } }) },
  { status: 403, body: JSON.stringify({ error: { ...refusal, retryable: true } }) },
  { status: 403, body: JSON.stringify({ error: { ...refusal, code: 'FORBIDDEN' } }) },
  { status: 429, body: JSON.stringify({ error: refusal }) },
  { status: 502, body: JSON.stringify({ error: refusal }) }
])(
  'does not rotate or revoke the binding on temporary discovery failure %#',
  async ({ status, body }) => {
    request.mockResolvedValueOnce(new Response(body, { status }))
    const control = start()
    await expect(control.gateway()).rejects.not.toBeInstanceOf(PairingAuthError)
    await expect(control.token()).resolves.toBe(tokens.accessToken)
    expect(request).toHaveBeenCalledTimes(1)
    expect(saveTokens).not.toHaveBeenCalled()
  }
)
