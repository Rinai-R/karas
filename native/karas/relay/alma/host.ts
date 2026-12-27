import { randomBytes, randomInt, randomUUID } from 'node:crypto'
import { mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { hostname } from 'node:os'
import { join } from 'node:path'
import { Agent } from './agent'
import { INVITE_MS, PAIR_PATH, RPC_PATH, SECRET, relayOrigin } from './protocol'

type Device = { id: string; code: string }
type Pairing = {
  code: string
  approve: (device: Device) => void
  signal: AbortSignal
  registering?: Agent
}
type Invitation = {
  agent: Agent
  expiresAt: number
  timer: NodeJS.Timeout
  pending?: Pairing
  used: boolean
}

function readDevices(path: string): Device[] {
  let json: string
  try {
    json = readFileSync(path, 'utf8')
  } catch (error) {
    if (error instanceof Error && 'code' in error && error.code === 'ENOENT') return []
    throw error
  }
  const devices = JSON.parse(json)
  if (!Array.isArray(devices) || !devices.every(d => typeof d?.id === 'string' && typeof d.code === 'string' && SECRET.test(d.code))) {
    throw new Error('Invalid saved Alma devices')
  }
  return devices
}

export async function startHost(opts: {
  url: string
  dir: string
  token?: string
  request: (method: string, params: unknown, signal?: AbortSignal, push?: (value: unknown) => void) => Promise<unknown>
}) {
  const url = relayOrigin(opts.url)
  const path = join(opts.dir, 'alma-devices.json')
  const devices = new Map<string, { device: Device; agent: Agent }>()
  let invitation: Invitation | undefined
  let closed = false

  function persist(next: Device[]) {
    mkdirSync(opts.dir, { recursive: true, mode: 0o700 })
    const temp = `${path}.${randomUUID()}`
    try {
      writeFileSync(temp, JSON.stringify(next), { flag: 'wx', mode: 0o600 })
      renameSync(temp, path)
    } finally {
      rmSync(temp, { force: true })
    }
  }

  function serve(device: Device) {
    return new Agent(url, opts.token, device.code, async ({ path, body, signal, head, write }) => {
      if (closed || !devices.has(device.id) || path !== RPC_PATH || !body) {
        throw new Error('Karas RPC access denied')
      }
      const payload = JSON.parse(new TextDecoder().decode(body))
      if (typeof payload?.method !== 'string') throw new Error('Invalid Karas RPC')
      if (payload.method === 'chat.follow') {
        await head({'content-type':'application/x-ndjson'})
        const stop = new AbortController()
        const abort = () => stop.abort()
        if (signal.aborted) return
        signal.addEventListener('abort',abort,{once:true})
        let pending = Promise.resolve()
        try {
          await opts.request(payload.method, payload.params, stop.signal, frame => {
            pending = pending.then(()=>write(Buffer.from(JSON.stringify(frame)+'\n'))).catch(abort)
          })
          await pending
        } finally {
          signal.removeEventListener('abort',abort)
        }
        return
      }
      return opts.request(payload.method, payload.params)
    })
  }

  function cancelInvite() {
    if (!invitation) return
    clearTimeout(invitation.timer)
    invitation.pending?.registering?.close()
    invitation.agent.close()
    invitation = undefined
  }

  await Promise.all(readDevices(path).map(async device => {
    const agent = serve(device)
    devices.set(device.id, { device, agent })
    // Keep devices available for revocation while the relay is offline.
    await agent.start().catch(() => {})
  }))

  return {
    async status() {
      const active = [...devices.values()]
      return {
        devices: active.map(({ device: { id }, agent }) => ({
          id, name: `Karas ${id.slice(0, 6)}`, connected: agent.connected
        })),
        error: invitation?.agent.error ?? active.find(item => item.agent.error)?.agent.error
      }
    },

    async invite() {
      if (closed) throw new Error('Alma host closed')
      cancelInvite()
      const code = randomBytes(32).toString('base64url')
      const expiresAt = Date.now() + INVITE_MS
      const agent = new Agent(url, opts.token, code, async ({ path, head, signal }) => {
        if (path !== PAIR_PATH || current !== invitation || current.used || current.pending || Date.now() >= expiresAt) {
          throw new Error('Alma invitation unavailable')
        }
        const approval = Promise.withResolvers<Device>()
        const digits = randomInt(100_000_000).toString().padStart(8, '0')
        current.pending = { code: digits, approve: approval.resolve, signal }
        signal.addEventListener('abort', () => {
          current.pending?.registering?.close()
          current.pending = undefined
          approval.reject(new Error('Alma pairing cancelled'))
        }, { once: true })
        // Deliver the digits immediately, then release the credential only to this response.
        const [device] = await Promise.all([approval.promise, head({
          'x-karas-code': digits,
          'x-karas-host': encodeURIComponent(hostname())
        })])
        return device
      })
      const current: Invitation = { agent, expiresAt, timer: setTimeout(cancelInvite, INVITE_MS), used: false }
      invitation = current
      try {
        await agent.start()
        if (invitation !== current) throw new Error('Alma invitation cancelled')
        const ticket = Buffer.from(JSON.stringify({ v: 1, url, code, expiresAt })).toString('base64url')
        return { ticket, expiresAt }
      } catch (error) {
        if (invitation === current) cancelInvite()
        throw error
      }
    },

    async confirm(code: string) {
      const current = invitation
      const pending = current?.pending
      if (!current || !pending || pending.registering || current.used || pending.code !== code || Date.now() >= current.expiresAt) {
        throw new Error('Incorrect or expired Alma pairing code')
      }
      const device = { id: randomUUID(), code: randomBytes(32).toString('base64url') }
      const agent = serve(device)
      pending.registering = agent
      try {
        await agent.start()
        if (current !== invitation || pending.signal.aborted || Date.now() >= current.expiresAt) {
          throw new Error('Alma invitation expired')
        }
        persist([...devices.values()].map(item => item.device).concat(device))
        devices.set(device.id, { device, agent })
        current.used = true
        current.pending = undefined
        pending.approve(device)
      } catch (error) {
        pending.registering = undefined
        agent.close()
        throw error
      }
    },

    async revoke(id: string) {
      const entry = devices.get(id)
      if (!entry) throw new Error('Unknown Alma device')
      persist([...devices.values()].filter(item => item !== entry).map(item => item.device))
      devices.delete(id)
      entry.agent.close()
    },

    async close() {
      closed = true
      cancelInvite()
      for (const { agent } of devices.values()) agent.close()
    }
  }
}
