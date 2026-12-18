import { z } from 'zod'
import { lazyZodSchema } from '../../schema/lazy-zod-schema'
import type { RemoteInvite, RemotePeer, RemoteTokens } from './contract'
import { checkActive, type Session } from './pairing-wire'

const maxLifetime = 240_000
const key = lazyZodSchema(() => z.string().regex(/^[A-Za-z0-9_-]{42}[AEIMQUYcgkosw048]$/))
const device = lazyZodSchema(() =>
  z.object({
    deviceId: z.union([z.uuid(), z.ulid()]),
    identityKey: key,
    role: z.enum(['host', 'client'])
  })
)
const timestamp = lazyZodSchema(() => z.number().int().positive())
const sessionSchema = lazyZodSchema(() =>
  z.object({
    v: z.literal(1),
    sessionId: z.uuid(),
    host: device,
    scanSecret: key,
    serverPublicKey: key,
    expiresAt: timestamp
  })
)
const claimSchema = lazyZodSchema(() =>
  z.object({
    state: z.literal('claimed'),
    verificationCode: z.string().regex(/^\d{8}$/),
    expiresAt: timestamp
  })
)
const token = lazyZodSchema(() =>
  z
    .string()
    .max(8192)
    .refine((value) => {
      const size = new TextEncoder().encode(value).length
      return size >= 16 && size <= 8192
    })
)
const tokensSchema = lazyZodSchema(() =>
  z.strictObject({
    accessToken: token,
    accessTokenExpiresAt: timestamp,
    refreshToken: token,
    refreshTokenExpiresAt: timestamp
  })
)
const statusSchema = lazyZodSchema(() =>
  z.object({
    v: z.literal(1),
    sessionId: z.uuid(),
    expiresAt: timestamp,
    state: z.enum(['claimed', 'approved', 'completed']),
    host: device,
    mobile: device,
    submissionId: z.string().nullable(),
    attemptConsumed: z.boolean(),
    credentials: z
      .object({
        device,
        accountKind: z.enum(['device_only', 'standard']),
        inboundOnly: z.boolean(),
        pairingRestricted: z.boolean(),
        tokens: z.unknown()
      })
      .nullable()
  })
)

// Neither raw server text nor schema diagnostics may reach logs or UI.
function parse<T>(schema: z.ZodType<T>, value: unknown): T {
  const result = schema.safeParse(value)
  if (!result.success) {
    throw new Error('Invalid remote pairing response')
  }
  return result.data
}

function assertPeer(
  peer: z.infer<typeof device>,
  role: 'host' | 'client',
  pinned: RemotePeer
): void {
  if (
    peer.role !== role ||
    peer.deviceId !== pinned.deviceId ||
    peer.identityKey !== pinned.identityKey
  ) {
    throw new Error('Remote pairing identity changed')
  }
}

export function checkInvite(invite: RemoteInvite, signal: AbortSignal): void {
  checkActive(signal, invite.expiresAt)
  if (
    !Number.isSafeInteger(invite.expiresAt) ||
    invite.expiresAt > Date.now() + maxLifetime ||
    !key.safeParse(invite.ticket).success
  ) {
    throw new Error('Invalid remote pairing invitation')
  }
}

export function readSession(value: unknown, host: RemotePeer, signal: AbortSignal) {
  const session = parse(sessionSchema, value)
  assertPeer(session.host, 'host', host)
  checkActive(signal, session.expiresAt)
  if (session.expiresAt > Date.now() + maxLifetime) {
    throw new Error('Invalid remote pairing expiry')
  }
  return session
}

export function readClaim(value: unknown, session: Session): string {
  const result = parse(claimSchema, value)
  if (result.expiresAt !== session.expiresAt) {
    throw new Error('Remote pairing expiry changed')
  }
  return result.verificationCode
}

export function readTokens(value: unknown): RemoteTokens {
  const tokens = parse(tokensSchema, value)
  const now = Date.now()
  if (tokens.accessTokenExpiresAt <= now || tokens.refreshTokenExpiresAt <= now) {
    throw new Error('Remote credentials expired')
  }
  return tokens
}

export function readStatus(
  value: unknown,
  session: Session,
  phone?: RemotePeer,
  submissionId?: string
) {
  const status = parse(statusSchema, value)
  if (status.sessionId !== session.sessionId || status.expiresAt !== session.expiresAt) {
    throw new Error('Remote pairing session changed')
  }
  assertPeer(status.host, 'host', session.host)
  const { deviceId, identityKey } = status.mobile
  if (deviceId === session.host.deviceId || identityKey === session.host.identityKey) {
    throw new Error('Remote pairing device conflict')
  }
  assertPeer(status.mobile, 'client', phone ?? status.mobile)
  if (session.side === 'host') {
    if (submissionId === undefined) {
      if (status.state !== 'claimed' || status.attemptConsumed || status.submissionId !== null) {
        throw new Error('Remote pairing attempt already used')
      }
    } else if (
      status.submissionId !== submissionId ||
      !status.attemptConsumed ||
      status.state === 'claimed'
    ) {
      throw new Error('Remote pairing confirmation changed')
    }
  }
  const mobile = { deviceId, identityKey }
  const { credentials } = status
  if (status.state !== 'completed') {
    if (credentials) {
      throw new Error('Premature remote credentials')
    }
    return { mobile, state: status.state }
  }
  if (!credentials) {
    throw new Error('Missing remote credentials')
  }
  const isHost = session.side === 'host'
  assertPeer(credentials.device, isHost ? 'host' : 'client', session.local)
  if (isHost && credentials.pairingRestricted && !credentials.inboundOnly) {
    throw new Error('Invalid remote host permissions')
  }
  return { mobile, state: status.state, tokens: readTokens(credentials.tokens) }
}
