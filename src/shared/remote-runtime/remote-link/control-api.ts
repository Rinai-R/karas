import type { RemoteOptions, RemoteRtcFactory } from './contract'
import { record } from './control-protocol'
import { createGateway } from './gateway'
import { refreshTokens } from './pairing'
import { PairingAuthError } from './pairing-wire'
import { readRestBody, redirected, restAuthCode } from './rest'
import { validateRemoteServer } from './server'

export type IceServers = Parameters<RemoteRtcFactory>[0]['iceServers']
export type ControlApi = {
  gateway(): Promise<{ url: string; cached: boolean }>
  gatewayOnline(): void
  forgetGateway(): void
  token(rejected?: string): Promise<string>
  verify(signal: AbortSignal): Promise<boolean>
  ice(connectionId: string, signal: AbortSignal): Promise<IceServers>
}

// Both native fetch and token persistence can outlive the socket that started the operation.
async function bounded<T>(
  parent: AbortSignal,
  ms: number,
  run: (signal: AbortSignal) => Promise<T>
): Promise<T> {
  if (parent.aborted) {
    throw new Error('Control closed')
  }
  const operation = new AbortController()
  const cancel = () => operation.abort()
  parent.addEventListener('abort', cancel)
  const timer = setTimeout(cancel, ms)
  try {
    const stopped = new Promise<never>((_, reject) => {
      operation.signal.addEventListener(
        'abort',
        () => reject(new Error('Control request aborted')),
        { once: true }
      )
    })
    return await Promise.race([run(operation.signal), stopped])
  } finally {
    clearTimeout(timer)
    parent.removeEventListener('abort', cancel)
    operation.abort()
  }
}

function parseIceServers(value: unknown): IceServers {
  const servers: IceServers = []
  if (!record(value) || !Array.isArray(value.iceServers)) {
    return servers
  }
  for (const item of value.iceServers) {
    if (!record(item)) {
      continue
    }
    const urls: unknown[] = Array.isArray(item.urls) ? item.urls : [item.urls]
    const stun: string[] = []
    const turn: string[] = []
    for (const url of urls) {
      if (typeof url !== 'string') {
        continue
      }
      if (/^stuns?:[^\s@/#]+$/i.test(url)) {
        stun.push(url)
      }
      if (/^turns?:[^\s@/#]+$/i.test(url)) {
        turn.push(url)
      }
    }
    if (stun.length) {
      servers.push({ urls: stun })
    }
    const { username, credential } = item
    if (
      turn.length &&
      typeof username === 'string' &&
      username &&
      typeof credential === 'string' &&
      credential
    ) {
      servers.push({ urls: turn, username, credential })
    }
  }
  return servers
}

export function createControlApi(options: RemoteOptions, lifetime: AbortSignal): ControlApi {
  const { binding, role, saveTokens } = options
  const server = validateRemoteServer(binding.server)
  let tokens = binding.tokens
  let refreshing: Promise<string> | undefined

  function token(rejected?: string): Promise<string> {
    if (refreshing) {
      return refreshing
    }
    if (tokens.accessToken !== rejected && Date.now() + 60000 < tokens.accessTokenExpiresAt) {
      return Promise.resolve(tokens.accessToken)
    }
    refreshing = bounded(lifetime, 12000, async (signal) => {
      const next = await refreshTokens({ ...binding, server, tokens }, signal)
      if (signal.aborted) {
        throw new Error('Token refresh cancelled')
      }
      await saveTokens(next)
      tokens = next
      return next.accessToken
    }).finally(() => {
      refreshing = undefined
    })
    return refreshing
  }

  async function get(url: string, signal: AbortSignal, routing = false): Promise<unknown> {
    let access = await token()
    for (let attempt = 0; ; attempt++) {
      if (signal.aborted) {
        throw new Error('Request cancelled')
      }
      const response = await fetch(url, {
        method: 'GET',
        headers: {
          Authorization: `Bearer ${access}`,
          ...(routing && role === 'host' ? { 'X-DSH-Shared-Gateway': '1' } : {})
        },
        cache: 'no-store',
        credentials: 'omit',
        redirect: 'error',
        signal
      })
      if (signal.aborted || redirected(response, url)) {
        throw new Error('Invalid control response')
      }
      if (routing && [404, 405, 501].includes(response.status)) {
        return undefined
      }
      const value = await readRestBody(response, 65_536)
      if (value === undefined || signal.aborted) {
        throw new Error('Invalid control response')
      }
      if (response.ok) {
        return value
      }
      const code = restAuthCode(response.status, value)
      if (!code) {
        throw new Error('Request rejected')
      }
      if (code === 'DEVICE_REVOKED' || (attempt > 0 && code === 'AUTH_INVALID')) {
        throw new PairingAuthError(code)
      }
      if (attempt > 0) {
        // The GET only tested the bearer. Keep the rotated pair for the next dial.
        throw new Error('Access token expired after refresh')
      }
      access = await token(access)
    }
  }

  const hostId = role === 'host' ? binding.local.deviceId : binding.peer.deviceId
  const path =
    role === 'host' ? '/api/v1/routing/host' : `/api/v1/routing/hosts/${encodeURIComponent(hostId)}`
  const { gateway, gatewayOnline, forgetGateway, turnOrigin } = createGateway(
    server,
    binding.local.deviceId,
    hostId,
    () => bounded(lifetime, 10_000, (signal) => get(server + path, signal, true))
  )

  return {
    gateway,
    gatewayOnline,
    forgetGateway,
    token,
    verify(signal: AbortSignal) {
      const { peer } = binding
      return bounded(signal, 10000, async (current) => {
        const value = await get(
          `${server}/api/v1/devices/${encodeURIComponent(peer.deviceId)}`,
          current
        )
        return (
          record(value) &&
          value.deviceId === peer.deviceId &&
          value.identityKey === peer.identityKey &&
          value.role === (role === 'host' ? 'client' : 'host') &&
          typeof value.membershipId === 'string' &&
          value.membershipId.length > 0
        )
      })
    },
    ice(connectionId: string, signal: AbortSignal) {
      return bounded(signal, 5000, async (current) => {
        const value = await get(
          `${turnOrigin()}/api/v1/turn/credentials?connection_id=${encodeURIComponent(connectionId)}`,
          current
        )
        return parseIceServers(value)
      })
    }
  }
}
