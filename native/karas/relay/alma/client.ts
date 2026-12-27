import { RelayE2EClient } from './relayE2E/client'
import { b64uDecode } from './relayE2E/crypto'
import { INVITE_MS, PAIR_PATH, RPC_PATH, SECRET, relayOrigin } from './protocol'

type Credentials = { url: string; code: string; id: string }

function open({ url, code }: { url: string; code: string }) {
  if (typeof code !== 'string' || !SECRET.test(code)) throw new Error('Invalid Alma credentials')
  const platform=globalThis as typeof globalThis & {KarasWebSocket?:typeof WebSocket}
  return new RelayE2EClient({serverUrl:relayOrigin(url), code, WebSocketImpl:platform.KarasWebSocket})
}

export async function pair(
  ticket: string,
  onCode: (code: string, hostName: string) => void,
  signal: AbortSignal
): Promise<Credentials> {
  if (signal.aborted) throw signal.reason
  if (ticket.length > 2048) throw new Error('Invalid Alma invitation')
  const invite = JSON.parse(new TextDecoder().decode(b64uDecode(ticket)))
  if (invite?.v !== 1 || !Number.isSafeInteger(invite.expiresAt)) throw new Error('Invalid Alma invitation')
  const remaining = Math.min(INVITE_MS, invite.expiresAt - Date.now())
  if (remaining <= 0) throw new Error('Alma invitation expired')
  const client = open(invite)
  const timeout = setTimeout(() => client.close(), remaining)
  try {
    const response = await client.fetch(PAIR_PATH, { method: 'POST', signal })
    const code = response.headers.get('x-karas-code')
    if (!response.ok || !code || !/^\d{8}$/.test(code)) throw new Error('Alma pairing unavailable')
    onCode(code, decodeURIComponent(response.headers.get('x-karas-host') || 'Karas'))
    const device = await response.json()
    if (typeof device?.code !== 'string' || !SECRET.test(device.code) || typeof device.id !== 'string') {
      throw new Error('Alma pairing failed')
    }
    return { url: relayOrigin(invite.url), code: device.code, id: device.id }
  } finally {
    clearTimeout(timeout)
    client.close()
  }
}

export async function connect(credentials: unknown, _save: (next: Credentials) => Promise<void>) {
  if (!credentials || typeof credentials!=='object' || !('code' in credentials) || typeof credentials.code!=='string' || !('url' in credentials) || typeof credentials.url!=='string') throw new Error('Invalid Alma credentials')
  const client = open({code:credentials.code,url:credentials.url})
  try {
    await client.connect()
  } catch (error) {
    client.close()
    throw error
  }
  let closed = false
  return {
    async call(method: string, params: unknown) {
      if (closed) throw new Error('Alma connection closed')
      const controller = new AbortController()
      const timeout = setTimeout(() => controller.abort(), 60_000)
      try {
        const response = await client.fetch(RPC_PATH, {
          method: 'POST',
          body: JSON.stringify({ method, params }),
          signal: controller.signal
        })
        if (!response.ok) throw new Error(`Alma rejected the request (${response.status})`)
        return await response.json()
      } finally {
        clearTimeout(timeout)
      }
    },
    async follow(id:string, signal:AbortSignal, receive:(frame:unknown)=>void) {
      const response = await client.fetch(RPC_PATH, {
        method:'POST', signal, body:JSON.stringify({method:'chat.follow',params:{id}})
      })
      await readChatFrames(response,receive)
    },
    close() {
      closed = true
      client.close()
    }
  }
}

export async function readChatFrames(response:Response, receive:(value:unknown)=>void) {
  if (!response.ok || !response.body) throw new Error('Chat connection unavailable')
  const reader = response.body.getReader()
  const decoder = new TextDecoder()
  let pending = ''
  try {
    for (;;) {
      const {value,done} = await reader.read()
      if (done) return
      pending += decoder.decode(value,{stream:true})
      let end: number
      while ((end=pending.indexOf('\n')) >= 0) {
        receive(JSON.parse(pending.slice(0,end)))
        pending=pending.slice(end+1)
      }
    }
  } finally {
    await reader.cancel().catch(()=>{})
  }
}
