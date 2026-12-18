import type {
  RemoteBinding,
  RemoteHostOffer,
  RemoteInvite,
  RemotePeer,
  RemoteTokens
} from './contract'
import { uuidV7 } from './pairing-encoding'
import { checkInvite, readClaim, readSession, readStatus, readTokens } from './pairing-validation'
import {
  checkActive,
  descriptor,
  newIdentity,
  nextPoll,
  PairingRequestError,
  post,
  type Session,
  sessionsPath,
  signed
} from './pairing-wire'
import { validateRemoteServer } from './server'

export async function createHostOffer(
  server: string,
  signal: AbortSignal
): Promise<RemoteHostOffer> {
  checkActive(signal)
  const origin = validateRemoteServer(server)
  const identity = newIdentity()
  const body = JSON.stringify({ v: 1, device: descriptor(identity, 'host') })
  const result = readSession(await post(origin, sessionsPath, body, signal), identity, signal)
  // The invitation is public. Never include the host secret or recovery material in it.
  const host = { deviceId: identity.deviceId, identityKey: identity.identityKey }
  return {
    invite: { server: origin, ticket: result.scanSecret, host, expiresAt: result.expiresAt },
    identity,
    sessionId: result.sessionId,
    serverPublicKey: result.serverPublicKey
  }
}

function hostSession(offer: RemoteHostOffer): Session {
  const { invite, identity, sessionId, serverPublicKey } = offer
  if (
    invite.host.deviceId !== identity.deviceId ||
    invite.host.identityKey !== identity.identityKey
  ) {
    throw new Error('Remote pairing identity changed')
  }
  return {
    server: validateRemoteServer(invite.server),
    host: invite.host,
    expiresAt: invite.expiresAt,
    local: identity,
    sessionId,
    serverPublicKey,
    side: 'host'
  }
}

// A second click must never submit a second code, even while the first response is in flight.
const submitted = new WeakSet<RemoteHostOffer>()
const confirming = new WeakMap<RemoteHostOffer, AbortController>()

export async function confirmHostOffer(
  offer: RemoteHostOffer,
  code: string,
  signal: AbortSignal
): Promise<RemoteBinding> {
  checkInvite(offer.invite, signal)
  if (!/^\d{8}$/.test(code)) {
    throw new Error('Enter the eight digits from the phone')
  }
  if (submitted.has(offer) || confirming.has(offer)) {
    throw new Error('Remote pairing attempt already used')
  }
  const session = hostSession(offer)
  const controller = new AbortController()
  const abort = (): void => controller.abort()
  signal.addEventListener('abort', abort, { once: true })
  confirming.set(offer, controller)
  try {
    // Pin the claimant before consuming the one permitted verification attempt.
    const initial = await signed(session, 'status', controller.signal)
    const { mobile } = readStatus(initial, session)
    checkActive(controller.signal, session.expiresAt)
    submitted.add(offer)
    const submissionId = uuidV7()
    const body = JSON.stringify({ submissionId, verificationCode: code })
    const result = await signed(session, 'confirm', controller.signal, body)
    return await finishPairing(session, mobile, controller.signal, result, submissionId)
  } finally {
    confirming.delete(offer)
    signal.removeEventListener('abort', abort)
  }
}

export async function cancelHostOffer(offer: RemoteHostOffer): Promise<void> {
  submitted.add(offer)
  confirming.get(offer)?.abort()
  if (offer.invite.expiresAt <= Date.now()) {
    return
  }
  await signed(hostSession(offer), 'cancel', new AbortController().signal)
}

export async function pairPhone(
  invite: RemoteInvite,
  showCode: (code: string) => void,
  signal: AbortSignal
): Promise<RemoteBinding> {
  checkInvite(invite, signal)
  const server = validateRemoteServer(invite.server)
  const { ticket, expiresAt } = invite
  const host = { deviceId: invite.host.deviceId, identityKey: invite.host.identityKey }
  const value = await post(
    server,
    '/api/v1/device-pairing/resolve',
    JSON.stringify({ ticket }),
    signal,
    expiresAt
  )
  const resolved = readSession(value, host, signal)
  if (resolved.scanSecret !== ticket || resolved.expiresAt !== expiresAt) {
    throw new Error('Remote pairing invitation changed')
  }
  const local = newIdentity()
  const session: Session = {
    side: 'mobile',
    local,
    server,
    host,
    expiresAt,
    sessionId: resolved.sessionId,
    serverPublicKey: resolved.serverPublicKey
  }
  const body = JSON.stringify({ scanSecret: ticket, device: descriptor(local, 'client') })
  try {
    const code = readClaim(await signed(session, 'claim', signal, body), session)
    checkActive(signal, expiresAt)
    showCode(code)
    await nextPoll(signal, expiresAt)
    const result = await signed(session, 'status', signal)
    return await finishPairing(session, local, signal, result)
  } finally {
    if (signal.aborted && Date.now() < expiresAt) {
      // A cancelled UI must not wait for a disconnected server. The request has its own timeout.
      void signed(session, 'cancel', new AbortController().signal).catch((error: unknown) => {
        if (!(error instanceof PairingRequestError)) {
          throw error
        }
      })
    }
  }
}

async function finishPairing(
  session: Session,
  mobile: RemotePeer,
  signal: AbortSignal,
  result: unknown,
  submissionId?: string
): Promise<RemoteBinding> {
  const { server, local, host, side, expiresAt } = session
  let status = readStatus(result, session, mobile, submissionId)
  while (!status.tokens) {
    await nextPoll(signal, expiresAt)
    const next = readStatus(await signed(session, 'status', signal), session, mobile, submissionId)
    if (status.state === 'approved' && next.state === 'claimed') {
      throw new Error('Remote pairing state regressed')
    }
    status = next
  }
  checkActive(signal, expiresAt)
  return { server, local, peer: side === 'host' ? mobile : host, tokens: status.tokens }
}

export async function refreshTokens(
  binding: RemoteBinding,
  signal: AbortSignal
): Promise<RemoteTokens> {
  const { server, local, tokens } = binding
  const { refreshToken, refreshTokenExpiresAt } = tokens
  checkActive(signal, refreshTokenExpiresAt)
  const body = JSON.stringify({ deviceId: local.deviceId, refreshToken })
  const updated = readTokens(
    await post(server, '/api/v1/auth/refresh', body, signal, refreshTokenExpiresAt)
  )
  checkActive(signal)
  if (updated.refreshToken === refreshToken) {
    throw new Error('Remote credentials were not rotated')
  }
  return updated
}
