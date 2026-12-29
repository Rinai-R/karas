import { x25519 } from '@noble/curves/ed25519'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { z } from 'zod'
import type { RemoteHostOffer } from './contract'
import {
  cancelHostOffer,
  confirmHostOffer,
  createHostOffer,
  pairPhone,
  refreshTokens
} from './pairing'
import { encodeBase64Url } from './pairing-encoding'
import { PairingAccountError, PairingAuthError, PairingRequestError } from './pairing-wire'

const server = 'https://pair.example.test'
const now = 1_800_000_000_000
const expiresAt = now + 120_000
const sessionId = '019332ab-1221-7456-abcd-8762abcdec12'
const secret = new Uint8Array(32).fill(7)
const serverPublicKey = encodeBase64Url(x25519.getPublicKey(new Uint8Array(32).fill(22)))
const ticket = encodeBase64Url(new Uint8Array(32).fill(9))
const host = {
  deviceId: '019332ab-1221-7456-abcd-8762abcdec13',
  identityKey: encodeBase64Url(x25519.getPublicKey(secret))
}
const mobile = {
  deviceId: '019332ab-1221-7456-abcd-8762abcdec14',
  identityKey: encodeBase64Url(x25519.getPublicKey(new Uint8Array(32).fill(10)))
}
const invite = { server, host, ticket, expiresAt }
const offer: RemoteHostOffer = {
  invite,
  sessionId,
  serverPublicKey,
  identity: { ...host, privateKey: encodeBase64Url(secret) }
}
const resolved = {
  v: 1,
  sessionId,
  serverPublicKey,
  expiresAt,
  host: { ...host, role: 'host' },
  scanSecret: ticket
}
const claimed = {
  v: 1,
  sessionId,
  state: 'claimed',
  expiresAt,
  attemptConsumed: false,
  submissionId: null,
  host: resolved.host,
  mobile: { ...mobile, role: 'client' },
  credentials: null
}
const tokens = {
  accessToken: 'a'.repeat(32),
  accessTokenExpiresAt: now + 60_000,
  refreshToken: 'b'.repeat(32),
  refreshTokenExpiresAt: now + 500_000
}
const credentials = {
  device: claimed.host,
  accountKind: 'device_only',
  inboundOnly: true,
  pairingRestricted: true,
  tokens
}
const complete = { ...claimed, state: 'completed', attemptConsumed: true, credentials }
const code = '00123456'
const signal = new AbortController().signal
const deviceRequest = z.object({
  device: z.object({ deviceId: z.string(), identityKey: z.string(), role: z.string() })
})

type RequestInfo = { path: string; body: string; proof: string | null }
function serve(answer: (request: RequestInfo) => Response | Promise<Response>): RequestInfo[] {
  const requests: RequestInfo[] = []
  vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
    if (typeof init.body !== 'string') {
      throw new Error('Expected a JSON POST')
    }
    const request = {
      path: new URL(url).pathname,
      body: init.body,
      proof: new Headers(init.headers).get('X-DSH-Pairing-Proof')
    }
    requests.push(request)
    return Promise.resolve(answer(request))
  })
  return requests
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] })
  vi.setSystemTime(now)
})
afterEach(() => {
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

it('isolates each invitation and keeps the host secret off the wire and QR', async () => {
  const requests = serve(({ body }) =>
    Response.json({ ...resolved, host: deviceRequest.parse(JSON.parse(body)).device })
  )
  const first = await createHostOffer(server, signal)
  const next = await createHostOffer(server, signal)
  expect(first.invite.host.deviceId).not.toBe(next.invite.host.deviceId)
  expect(first.invite.host.identityKey).not.toBe(next.invite.host.identityKey)
  expect(JSON.stringify([requests, first.invite, next.invite])).not.toContain('privateKey')
  expect(JSON.stringify([requests, first.invite])).not.toContain(first.identity.privateKey)
})

it('recovers a lost confirmation with the same signed bytes and refuses a second attempt', async () => {
  let lost = false
  const requests = serve(({ path, body }) => {
    if (path.endsWith('/host/status')) {
      return Response.json(claimed)
    }
    if (!lost) {
      lost = true
      throw new TypeError('Lost reply')
    }
    const { submissionId } = z.object({ submissionId: z.uuid() }).parse(JSON.parse(body))
    return Response.json({ ...complete, submissionId })
  })
  const pending = { ...offer }
  const result = await confirmHostOffer(pending, code, signal)
  expect(result).toEqual({ server, local: offer.identity, peer: mobile, tokens })
  await expect(confirmHostOffer(pending, code, signal)).rejects.toThrow(/already used/)
  expect(requests).toHaveLength(3)
  // Independently derived X25519, HKDF-SHA256 and HMAC answer for the fixed keys above.
  expect(requests[0]?.proof).toBe('r0r_GAiMA10zhyuRmOUkJYguM3Xd1bzPxW_WxrJvlig')
  expect(requests[1]?.body).toContain(`"verificationCode":"${code}"`)
  expect(requests[1]).toEqual(requests[2])
})

it.each([
  { mobile: { ...claimed.mobile, identityKey: serverPublicKey } },
  { host: { ...claimed.host, deviceId: mobile.deviceId } },
  { expiresAt: expiresAt + 1 },
  { sessionId: host.deviceId },
  { submissionId: 'earlier' },
  { credentials: { ...credentials, device: claimed.mobile } },
  { credentials: { ...credentials, inboundOnly: false } },
  { credentials: null }
])('rejects a changed status after pinning the claimant %#', async (change) => {
  serve(({ path, body }) => {
    if (path.endsWith('/host/status')) {
      return Response.json(claimed)
    }
    const { submissionId } = z.object({ submissionId: z.uuid() }).parse(JSON.parse(body))
    return Response.json({ ...complete, submissionId, ...change })
  })
  await expect(confirmHostOffer({ ...offer }, code, signal)).rejects.toThrow(/remote/i)
})

it('does not send the verification code against an already completed session', async () => {
  const requests = serve(() => Response.json(complete))
  await expect(confirmHostOffer({ ...offer }, code, signal)).rejects.toThrow(/already used/)
  expect(requests.map((request) => request.path)).toEqual([
    `/api/v1/device-pairing/sessions/${sessionId}/host/status`
  ])
})

it('cancels a pending confirmation even when the network ignores abort', async () => {
  const pending = { ...offer }
  const requests = serve(({ path }) =>
    path.endsWith('/cancel')
      ? Response.json({ state: 'cancelled' })
      : Promise.withResolvers<Response>().promise
  )
  const stopped = expect(confirmHostOffer(pending, code, signal)).rejects.toMatchObject({
    name: 'AbortError'
  })
  await cancelHostOffer(pending)
  await stopped
  expect(requests.at(-1)?.path).toMatch(/host\/cancel$/)
  expect(vi.getTimerCount()).toBe(0)
})

it('refuses expired or substituted invitations before sending a claim', async () => {
  const requests = serve(() =>
    Response.json({ ...resolved, host: { ...resolved.host, identityKey: serverPublicKey } })
  )
  const show = vi.fn()
  await expect(pairPhone({ ...invite, expiresAt: now }, show, signal)).rejects.toThrow(/expired/)
  await expect(pairPhone(invite, show, signal)).rejects.toThrow(/identity/)
  expect(show).not.toHaveBeenCalled()
  expect(requests.map((request) => request.path)).toEqual(['/api/v1/device-pairing/resolve'])
})

it('tells that the relay needs its account from a claim that got lost', async () => {
  let refusal: object = { code: 'PAIRING_REQUIRED' }
  serve((request) =>
    request.path.endsWith('/resolve')
      ? Response.json(resolved)
      : Response.json({ error: refusal }, { status: 403 })
  )
  await expect(pairPhone(invite, vi.fn(), signal)).rejects.toBeInstanceOf(PairingAccountError)
  refusal = { code: 'FORBIDDEN' }
  await expect(pairPhone(invite, vi.fn(), signal)).rejects.toThrow(/interrupted/)
})

it('shows the leading zeros, rotates the phone identity and rejects a replay for the earlier phone', async () => {
  let device = claimed.mobile
  const phones: string[] = []
  serve(({ path, body }) => {
    if (path.endsWith('/resolve')) {
      return Response.json(resolved)
    }
    if (path.endsWith('/claim')) {
      const phone = deviceRequest.parse(JSON.parse(body)).device
      if (!phones.length) {
        device = phone
      }
      phones.push(phone.identityKey)
      return Response.json({ state: 'claimed', expiresAt, verificationCode: code })
    }
    return Response.json({ ...complete, mobile: device, credentials: { ...credentials, device } })
  })
  const show = vi.fn()
  const first = pairPhone(invite, show, signal)
  await vi.advanceTimersByTimeAsync(1100)
  expect(await first).toMatchObject({ peer: host, tokens, local: { identityKey: phones[0] } })
  expect(show).toHaveBeenCalledWith(code)
  const second = expect(pairPhone(invite, show, signal)).rejects.toThrow(/identity/)
  await vi.advanceTimersByTimeAsync(1100)
  await second
  expect(phones[0]).not.toEqual(phones[1])
})

it('stops polling and sends a signed mobile cancellation on abort', async () => {
  const controller = new AbortController()
  const requests = serve(({ path }) =>
    Response.json(
      path.endsWith('/resolve') ? resolved : { state: 'claimed', expiresAt, verificationCode: code }
    )
  )
  const { promise, resolve } = Promise.withResolvers<string>()
  const pending = pairPhone(invite, resolve, controller.signal)
  await promise
  controller.abort()
  await expect(pending).rejects.toMatchObject({ name: 'AbortError' })
  await vi.advanceTimersByTimeAsync(2000)
  expect(requests.at(-1)?.path).toMatch(/mobile\/cancel$/)
  expect(requests.at(-1)?.proof).toMatch(/^[\w-]{43}$/)
  expect(requests.some((request) => request.path.endsWith('/status'))).toBe(false)
  expect(vi.getTimerCount()).toBe(0)
})

it('refreshes only the local device, refuses unrotated tokens and hides refusal contents', async () => {
  const binding = { server, local: offer.identity, peer: mobile, tokens }
  const next = { ...tokens, refreshToken: 'c'.repeat(32) }
  const requests = serve(() => Response.json(next))
  await expect(refreshTokens(binding, signal)).resolves.toEqual(next)
  expect(requests).toEqual([
    {
      path: '/api/v1/auth/refresh',
      body: JSON.stringify({ deviceId: host.deviceId, refreshToken: tokens.refreshToken }),
      proof: null
    }
  ])
  serve(() => Response.json(tokens))
  await expect(refreshTokens(binding, signal)).rejects.toThrow(/rotated/)
  serve(() => new Response(tokens.refreshToken, { status: 403 }))
  await expect(refreshTokens(binding, signal)).rejects.toThrow('Remote pairing request interrupted')
})

const rejection = {
  code: 'AUTH_INVALID',
  message: 'The device token was rejected',
  requestId: 'request-1',
  retryable: false
}

it.each([
  [401, 'AUTH_INVALID'],
  [401, 'TOKEN_EXPIRED'],
  [403, 'DEVICE_REVOKED']
] as const)('recognizes a definitive refresh refusal (%i %s)', async (status, code) => {
  serve(() => Response.json({ error: { ...rejection, code, details: {} } }, { status }))
  const binding = { server, local: offer.identity, peer: mobile, tokens }
  const result = refreshTokens(binding, signal)
  await expect(result).rejects.toBeInstanceOf(PairingAuthError)
  await expect(result).rejects.toHaveProperty('message', code)
})

it.each([
  { status: 403, body: '' },
  { status: 502, body: '<html>Bad gateway</html>' },
  { status: 401, body: '<html>Authenticate</html>' },
  { status: 401, body: '{' },
  { status: 403, body: 'null' },
  { status: 401, body: JSON.stringify(rejection) },
  { status: 401, body: JSON.stringify({ error: { code: 'AUTH_INVALID' } }) },
  { status: 503, body: JSON.stringify({ error: rejection }) },
  ...[
    { requestId: undefined },
    { requestId: ' ' },
    { message: null },
    { retryable: 'false' },
    { retryable: true },
    { details: [] },
    { code: 'MEMBERSHIP_REQUIRED' },
    { code: 'AUTH_REQUIRED' },
    { code: 'AUTH_INVALID ' },
    { message: 'a'.repeat(32_768) }
  ].map((change) => ({ status: 403, body: JSON.stringify({ error: { ...rejection, ...change } }) }))
])('keeps credentials for an unconfirmed refresh refusal %#', async ({ status, body }) => {
  serve(() => new Response(body, { status }))
  const result = refreshTokens({ server, local: offer.identity, peer: mobile, tokens }, signal)
  await expect(result).rejects.toBeInstanceOf(PairingRequestError)
  await expect(result).rejects.not.toBeInstanceOf(PairingAuthError)
  await expect(result).rejects.toThrow('Remote pairing request interrupted')
})
