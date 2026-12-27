import { createInterface } from 'node:readline'
import { startHost as dsh } from './dsh/host'
import { startHost as alma } from './alma/host'

// The parent owns the workspace. No HTTP port or desktop credential is exposed to the relay.
const send = (message: unknown) => process.stdout.write(JSON.stringify(message) + '\n')
const requests = new Map<number, { resolve: (value: unknown) => void, reject: (error: Error) => void, push?: (value: unknown) => void }>()
let serial = 0
function request(method: string, params: unknown, signal?: AbortSignal, push?: (value: unknown) => void) {
  signal?.throwIfAborted()
  if (requests.size >= 64) throw new Error('Too many pending requests')
  const {promise, resolve, reject} = Promise.withResolvers<unknown>()
  const rpc = ++serial
  const cancel = () => {
    if (requests.delete(rpc)) {
      send({rpc, method:'chat.cancel'})
      resolve(undefined)
    }
  }
  requests.set(rpc, {resolve, reject, push})
  signal?.addEventListener('abort',cancel,{once:true})
  send({rpc, method, params})
  return signal ? promise.finally(()=>signal.removeEventListener('abort',cancel)) : promise
}

interface RelayHost {
  status(): Promise<unknown>
  invite(): Promise<unknown>
  confirm(code: string): Promise<void>
  revoke(id: string): Promise<void>
  close(): Promise<void>
}
type Control = {method: string, params: Record<string, string>}
let host: RelayHost | undefined
async function control({method, params}: Control) {
  if (method === 'start') {
    if (host) throw new Error('Relay already active')
    const start = params.provider === 'dsh' ? dsh : alma
    host = await start({url:params.url, dir:params.dir, token:params.token, request})
    return host.status()
  }
  if (!host) throw new Error('Remote access is off')
  switch (method) {
    case 'status': return host.status()
    case 'invite': return host.invite()
    case 'confirm': await host.confirm(params.code); return host.status()
    case 'revoke': await host.revoke(params.id); return host.status()
    case 'close': await host.close(); host = undefined; return true
    default: throw new Error('Unsupported relay control')
  }
}
const lines = createInterface({input:process.stdin, crlfDelay:Infinity})
lines.on('line', line => {
  const packet = JSON.parse(line)
  if (packet.rpc) {
    const pending = requests.get(packet.rpc)
    if (packet.more) {
      pending?.push?.(packet.value)
      return
    }
    requests.delete(packet.rpc)
    if (packet.error) pending?.reject(new Error(packet.error))
    else pending?.resolve(packet.value)
    return
  }
  control(packet).then(value => send({id:packet.id, value}), error => send({id:packet.id, error:String(error.message || error)}))
})
lines.on('close', async () => { try { await host?.close() } finally { process.exit() } })
