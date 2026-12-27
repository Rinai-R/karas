import {
  createRemoteStreams,
  openRemoteControl,
  pairPhone,
  type RemoteBinding,
  type RemoteStream
} from '#remote-link'
import { socket } from './network'
import { readBinding, readInvitation, rpcResponse } from './protocol'

export async function pair(ticket: string, onCode: (code: string, hostName: string) => void, signal: AbortSignal) {
  const invite = readInvitation(ticket)
  try {
    return await pairPhone(invite, code => onCode(code, `Karas Desktop · ${invite.server}`), signal)
  } catch (error) {
    if (error instanceof Error && error.message === 'Remote pairing request interrupted') {
      throw new Error('DSH pairing interrupted. Check the connection. Single-account servers require a DSH account token on the desktop.')
    }
    throw error
  }
}

function rpc(stream: RemoteStream, method: string, params: unknown) {
  return new Promise<unknown>((resolve, reject) => {
    const timeout = setTimeout(() => {
      reject(new Error('DSH request timed out'))
      stream.close()
    }, 60_000)
    stream.onClose = () => {
      clearTimeout(timeout)
      reject(new Error('DSH connection lost'))
    }
    stream.onData = packet => {
      try {
        if (typeof packet !== 'string') throw new Error('Expected JSON')
        const response = rpcResponse.parse(JSON.parse(packet))
        if (response.ok) resolve(response.value)
        else reject(new Error(response.error))
      } catch {
        reject(new Error('Invalid DSH response'))
      } finally {
        stream.close()
      }
    }
    try {
      stream.send(JSON.stringify({ method, params }))
    } catch (error) {
      reject(error)
      stream.close()
    }
  })
}

type Streams = { open(): RemoteStream; close(): void }

export async function connect(credentials: unknown, save: (next: RemoteBinding) => Promise<void>) {
  let binding = readBinding(credentials)
  let active: Promise<Streams> | undefined
  let disconnect: (() => void) | undefined
  let closed = false

  function dial(): Promise<Streams> {
    if (closed) return Promise.reject(new Error('DSH client closed'))
    if (active) return active
    active = new Promise<Streams>((resolve, reject) => {
      const timeout = setTimeout(() => finish('CONNECTION_TIMEOUT'), 35_000)
      const stop = openRemoteControl({
        role: 'client', binding, socket,
        async saveTokens(tokens) {
          if (closed) throw new Error('DSH client closed')
          const next = { ...binding, tokens }
          await save(next)
          binding = next
        },
        onLink(link) {
          clearTimeout(timeout)
          resolve(createRemoteStreams(link, () => finish('CONNECTION_FAILED')))
        },
        onClose: finish
      })
      function finish(reason: string) {
        if (disconnect !== cancel) return
        disconnect = undefined
        active = undefined
        clearTimeout(timeout)
        stop()
        reject(new Error(`DSH ${reason}`))
      }
      const cancel = () => finish('CLOSED')
      disconnect = cancel
    })
    return active
  }

  // The host may have received credentials at the same time and still be opening its socket.
  try {
    await dial()
  } catch (error) {
    if (!(error instanceof Error) || !/^DSH (HOST_OFFLINE|CONNECTION_FAILED)$/.test(error.message)) throw error
    await new Promise(resolve => setTimeout(resolve, 750))
    await dial()
  }
  return {
    async call(method: string, params: unknown) {
      // Only new calls can redial. Replaying an interrupted command could run it twice.
      const streams = await dial()
      return rpc(streams.open(), method, params)
    },
    async follow(id:string, signal:AbortSignal, receive:(frame:unknown)=>void) {
      const streams = await dial()
      signal.throwIfAborted()
      const stream = streams.open()
      const {promise,resolve,reject} = Promise.withResolvers<void>()
      const end = () => resolve()
      try {
        stream.onClose = () => signal.aborted ? resolve() : reject(new Error('Chat disconnected'))
        stream.onData = packet => {
          try {
            if (typeof packet !== 'string') throw new Error('Invalid chat stream')
            const response = rpcResponse.parse(JSON.parse(packet))
            if (!response.ok) throw new Error(response.error)
            receive(response.value)
          } catch (error) { reject(error) }
        }
        signal.addEventListener('abort',end,{once:true})
        stream.send(JSON.stringify({method:'chat.follow',params:{id}}))
        await promise
      } finally {
        signal.removeEventListener('abort',end)
        stream.close()
      }
    },
    close() {
      closed = true
      disconnect?.()
    }
  }
}
