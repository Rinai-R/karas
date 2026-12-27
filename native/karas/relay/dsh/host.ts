import { createHash, randomUUID } from 'node:crypto'
import { mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import {
  acceptRemoteStreams,
  cancelHostOffer,
  confirmHostOffer,
  createHostOffer,
  descriptor,
  encodeBase64Url,
  openRemoteControl,
  refreshTokens,
  validateRemoteServer,
  type RemoteBinding,
  type RemoteHostOffer,
  type RemoteStream
} from '#remote-link'
import { socket } from './network'
import { readBinding, rpcRequest } from './protocol'

type Options = {
  url: string
  dir: string
  token?: string
  request(method: string, params: unknown, signal?: AbortSignal, push?: (value: unknown) => void): Promise<unknown>
}

type Device = {
  readonly binding: RemoteBinding
  readonly connected: boolean
  readonly error?: string
  close(): void
}

function serve(stream: RemoteStream, request: Options['request']) {
  let closed = false
  const controller = new AbortController()
  stream.onClose = () => { closed = true; controller.abort() }
  stream.onData = packet => {
    stream.onData = () => stream.close()
    if (typeof packet !== 'string') return stream.close()
    const { method, params } = rpcRequest.parse(JSON.parse(packet))
    void (async () => {
      try {
        if (method === 'chat.follow') {
          await request(method, params, controller.signal, value => {
            if (!closed) {
              try { stream.send(JSON.stringify({ok:true,value})) } catch { controller.abort(); stream.close() }
            }
          })
          return
        }
        const value = await request(method, params)
        if (!closed) stream.send(JSON.stringify({ ok: true, value }))
      } catch (error) {
        const message = error instanceof Error ? error.message : 'Remote request failed'
        if (!closed) stream.send(JSON.stringify({ ok: false, error: message }))
      } finally {
        stream.close()
      }
    })().catch(() => stream.close())
  }
}

// Each pairing has its own pinned host identity, control socket and independently revocable grant.
function listen(binding: RemoteBinding, persist: (next: RemoteBinding) => void, request: Options['request']): Device {
  let stop: () => void
  let retry: NodeJS.Timeout | undefined
  let stopped = false
  let delay = 500
  let connected = false
  let error: string | undefined

  function dial() {
    if (binding.tokens.refreshTokenExpiresAt <= Date.now()) {
      error = 'DSH credentials expired. Pair this device again.'
      return
    }
    stop = openRemoteControl({
      role: 'host', binding, socket,
      async saveTokens(tokens) {
        if (stopped) throw new Error('DSH host closed')
        const next = { ...binding, tokens }
        persist(next)
        binding = next
      },
      onReady() {
        delay = 500
        error = undefined
      },
      onLink(link) {
        connected = true
        acceptRemoteStreams(link, stream => serve(stream, request), () => { connected = false })
      },
      onClose(reason) {
        connected = false
        error = `DSH ${reason}`
        if (stopped || ['DEVICE_REVOKED', 'CONNECTION_REPLACED', 'AUTH_INVALID'].includes(reason)) return
        retry = setTimeout(dial, delay)
        delay = Math.min(delay * 2, 30_000)
      }
    })
  }
  dial()
  return {
    get binding() { return binding },
    get connected() { return connected },
    get error() { return error },
    close() {
      stopped = true
      clearTimeout(retry)
      stop?.()
    }
  }
}

async function unlink(binding: RemoteBinding) {
  const signal = AbortSignal.timeout(12_000)
  const tokens = binding.tokens.accessTokenExpiresAt > Date.now() + 5000
    ? binding.tokens : await refreshTokens(binding, signal)
  const result = await fetch(`${binding.server}/api/v1/device-memberships/${encodeURIComponent(binding.peer.deviceId)}`, {
    method: 'DELETE', redirect: 'error', credentials: 'omit', signal,
    headers: { Authorization: `Bearer ${tokens.accessToken}` }
  })
  if (!result.ok) throw new Error(`DSH membership removal refused (${result.status})`)
}

export async function startHost({ url, dir, request, token }: Options) {
  const server = validateRemoteServer(url)
  const folder = join(dir, `dsh-${createHash('sha256').update(server).digest('hex')}`)
  mkdirSync(folder, { recursive: true, mode: 0o700 })
  const devices = new Map<string, Device>()
  let pending: RemoteHostOffer | undefined
  let operation: AbortController | undefined
  let closed = false

  function persist(binding: RemoteBinding) {
    const file = join(folder, `${binding.peer.deviceId}.json`)
    const temp = join(folder, `${randomUUID()}.tmp`)
    try {
      writeFileSync(temp, JSON.stringify(binding), { flag: 'wx', mode: 0o600, flush: true })
      renameSync(temp, file)
    } finally {
      rmSync(temp, { force: true })
    }
  }

  const stored = readdirSync(folder).filter(name => name.endsWith('.json')).map(name => {
    const binding = readBinding(JSON.parse(readFileSync(join(folder, name), 'utf8')))
    if (binding.server !== server || `${binding.peer.deviceId}.json` !== name) {
      throw new Error('Invalid saved DSH binding')
    }
    return binding
  })
  for (const binding of stored) devices.set(binding.peer.deviceId, listen(binding, persist, request))

  function cancel() {
    operation?.abort()
    const offer = pending
    pending = undefined
    if (offer) void cancelHostOffer(offer).catch(() => { /* Unconfirmed tickets expire server-side. */ })
  }

  return {
    async status() {
      const peers = Array.from(devices, ([id, device]) => ({
        id, name: `Karas Mobile · ${id.slice(-6)}`, connected: device.connected
      }))
      const error = Array.from(devices.values()).find(device => device.error)?.error
      return { devices: peers, error }
    },
    async invite() {
      if (closed) throw new Error('DSH host closed')
      cancel()
      operation = new AbortController()
      const { signal } = operation
      const offer = await createHostOffer(server, signal)
      try {
        // Current single-account DSH deployments require one enrolled device before claiming.
        if (token) {
          const response = await fetch(`${server}/api/v1/devices/register`, {
            method: 'POST', redirect: 'error', credentials: 'omit',
            headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
            signal: AbortSignal.any([signal, AbortSignal.timeout(10_000)]),
            body: JSON.stringify({ v: 1, device: descriptor(offer.identity, 'host') })
          })
          if (!response.ok) throw new Error(`DSH host registration failed (${response.status}). Check the DSH account token.`)
        }
        signal.throwIfAborted()
        pending = offer
        const ticket = encodeBase64Url(new TextEncoder().encode(JSON.stringify(offer.invite)))
        return { ticket, expiresAt: offer.invite.expiresAt }
      } catch (error) {
        void cancelHostOffer(offer).catch(() => {})
        throw error
      }
    },
    async confirm(code: string) {
      if (!pending || !operation || closed) throw new Error('No active DSH invitation')
      if (!/^\d{8}$/.test(code)) throw new Error('Enter the eight digits from the phone')
      const { signal } = operation
      const offer = pending
      pending = undefined
      const binding = await confirmHostOffer(offer, code, signal)
      signal.throwIfAborted()
      const id = binding.peer.deviceId
      if (devices.has(id)) throw new Error('DSH device already paired')
      persist(binding)
      devices.set(id, listen(binding, persist, request))
    },
    async revoke(id: string) {
      const device = devices.get(id)
      if (!device) throw new Error('Unknown DSH device')
      rmSync(join(folder, `${id}.json`))
      devices.delete(id)
      device.close()
      try {
        await unlink(device.binding)
      } catch {
        throw new Error('Device removed locally. DSH could not confirm membership removal.')
      }
    },
    async close() {
      closed = true
      cancel()
      for (const device of devices.values()) device.close()
      devices.clear()
    }
  }
}
