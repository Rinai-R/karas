import { x25519 } from '@noble/curves/ed25519'
import { hkdf } from '@noble/hashes/hkdf'
import { hmac } from '@noble/hashes/hmac'
import { sha256 } from '@noble/hashes/sha256'
import { bytesToHex } from '@noble/hashes/utils'
import type { RemoteIdentity, RemotePeer } from './contract'
import { clientVersion, decodeBase64Url, encodeBase64Url, uuidV7 } from './pairing-encoding'
import { readRestBody, redirected, restAuthCode } from './rest'
import { validateRemoteServer } from './server'

export const sessionsPath = '/api/v1/device-pairing/sessions'
const maxResponse = 32_768

export function newIdentity(): RemoteIdentity {
  const secret = crypto.getRandomValues(new Uint8Array(32))
  try {
    return {
      deviceId: uuidV7(),
      identityKey: encodeBase64Url(x25519.getPublicKey(secret)),
      privateKey: encodeBase64Url(secret)
    }
  } finally {
    secret.fill(0)
  }
}

export function descriptor({ deviceId, identityKey }: RemotePeer, role: 'host' | 'client') {
  const platform = role === 'host' ? 'desktop' : 'mobile'
  const name = role === 'host' ? 'Karas Desktop' : 'Karas Mobile'
  return { deviceId, identityKey, role, name, platform, clientVersion }
}

export type Session = {
  server: string
  sessionId: string
  expiresAt: number
  host: RemotePeer
  local: RemoteIdentity
  serverPublicKey: string
  side: 'host' | 'mobile'
}

function proof(session: Session, path: string, body: string): string {
  const secret = decodeBase64Url(session.local.privateKey)
  const shared = x25519.getSharedSecret(secret, decodeBase64Url(session.serverPublicKey))
  const key = hkdf(sha256, shared, session.sessionId, `dsh-pairing-v1/${session.side}`, 32)
  try {
    const digest = bytesToHex(sha256(body))
    return encodeBase64Url(hmac(sha256, key, `POST\n${path}\n${digest}`))
  } finally {
    secret.fill(0)
    shared.fill(0)
    key.fill(0)
  }
}

function errorCode(body: unknown): unknown {
  return (body as { error?: { code?: unknown } } | null | undefined)?.error?.code
}

export class PairingRequestError extends Error {}
export class PairingAuthError extends PairingRequestError {}
// The relay only pairs a computer that was signed in to its account.
export class PairingAccountError extends PairingRequestError {}
class RequestLost extends PairingRequestError {
  constructor() {
    super('Remote pairing request interrupted')
  }
}

export function checkActive(signal: AbortSignal, expiresAt?: number): void {
  if (signal.aborted) {
    const error = new Error('Remote pairing cancelled')
    error.name = 'AbortError'
    throw error
  }
  if (expiresAt !== undefined && expiresAt <= Date.now()) {
    throw new PairingRequestError('Remote pairing expired')
  }
}

async function readResponse(response: Response, url: string): Promise<unknown> {
  if (redirected(response, url)) {
    throw new PairingRequestError('Unexpected remote redirect')
  }
  if (response.status === 401 || response.status === 403) {
    const body = await readRestBody(response, maxResponse)
    const code = restAuthCode(response.status, body)
    if (code) {
      throw new PairingAuthError(code)
    }
    if (errorCode(body) === 'PAIRING_REQUIRED') {
      throw new PairingAccountError('Remote relay requires its account on the computer')
    }
    throw new RequestLost()
  }
  if (response.status >= 500 || response.status === 429) {
    throw new RequestLost()
  }
  if (!response.ok) {
    throw new PairingRequestError('Remote pairing request refused')
  }
  const value = await readRestBody(response, maxResponse)
  if (value === undefined) {
    throw new PairingRequestError('Invalid remote response')
  }
  return value
}

export async function post(
  server: string,
  path: string,
  body: string,
  signal: AbortSignal,
  expiresAt?: number,
  signature?: string
): Promise<unknown> {
  checkActive(signal, expiresAt)
  const url = validateRemoteServer(server) + path
  const controller = new AbortController()
  // Older phone runtimes lack Promise.withResolvers. Race even native readers that ignore abort.
  const stopped = new Promise<void>((resolve) => {
    controller.signal.addEventListener('abort', () => resolve(), { once: true })
  })
  const cancel = (): void => controller.abort()
  signal.addEventListener('abort', cancel, { once: true })
  const timeout = Math.min(10_000, (expiresAt ?? Infinity) - Date.now())
  const timer = setTimeout(cancel, timeout)
  try {
    const request = fetch(url, {
      method: 'POST',
      redirect: 'error',
      credentials: 'omit',
      headers: {
        'content-type': 'application/json',
        ...(signature ? { 'X-DSH-Pairing-Proof': signature } : {})
      },
      signal: controller.signal,
      body
    })
    const result = await Promise.race([
      stopped,
      request.then((response) => readResponse(response, url))
    ])
    checkActive(signal, expiresAt)
    if (controller.signal.aborted) {
      throw new RequestLost()
    }
    return result
  } catch (error) {
    checkActive(signal, expiresAt)
    if (error instanceof PairingRequestError) {
      throw error
    }
    // Keep platform HTTP diagnostics and response snippets out of higher-level error messages.
    throw new RequestLost()
  } finally {
    clearTimeout(timer)
    signal.removeEventListener('abort', cancel)
    controller.abort()
  }
}

export async function signed(
  session: Session,
  action: 'claim' | 'status' | 'confirm' | 'cancel',
  signal: AbortSignal,
  body = '{}'
): Promise<unknown> {
  const endpoint = action === 'claim' ? action : `${session.side}/${action}`
  const path = `${sessionsPath}/${session.sessionId}/${endpoint}`
  const signature = proof(session, path, body)
  // A lost claim or confirmation can only be recovered with the original signed bytes.
  for (let attempt = 0; ; attempt++) {
    try {
      return await post(session.server, path, body, signal, session.expiresAt, signature)
    } catch (error) {
      if (!(error instanceof RequestLost) || action === 'cancel' || attempt > 0) {
        throw error
      }
    }
  }
}

export function nextPoll(signal: AbortSignal, expiresAt: number): Promise<void> {
  checkActive(signal, expiresAt)
  return new Promise((resolve) => {
    const finish = (): void => {
      clearTimeout(timer)
      signal.removeEventListener('abort', finish)
      resolve()
    }
    const timer = setTimeout(finish, Math.min(1000, expiresAt - Date.now()))
    signal.addEventListener('abort', finish, { once: true })
  })
}
