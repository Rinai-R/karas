import type { RemoteBinding, RemoteControlSocket, RemoteLink } from './contract'
import { decodeFrame, encodeFrame, initialLimits } from './control-protocol'
import { createNoise } from './noise'
import { decodeBase64Url, encodeBase64Url, uuidV7 } from './pairing-encoding'

/** The computer says something at least every ten seconds. After this long without it is gone. */
const SILENCE_MS = 35_000
const MOST_ADDRESSES = 8

type Way = {
  binding: RemoteBinding
  /** Where the computer said that it can be reached, such as `192.168.1.8:47821`. */
  addresses: string[]
  within: number
  socket: (url: string) => RemoteControlSocket
  onLink: (link: RemoteLink) => void
  /** None of the addresses leads there. Not told anymore once there is a link. */
  onFail: () => void
}

/** Connects to a computer on the same network without a relay, at whichever address answers first.
 * Only the paired computer can: both ends show the keys they were paired with. */
export function openDirect({ binding, addresses, within, socket, onLink, onFail }: Way): () => void {
  let over = false
  const tries = new Set<() => void>()
  const end = (): void => {
    over = true
    clearTimeout(deadline)
    tries.forEach((give) => give())
    tries.clear()
  }
  const fail = (): void => {
    if (!over) {
      end()
      onFail()
    }
  }
  const deadline = setTimeout(fail, within)
  for (const address of addresses.slice(0, MOST_ADDRESSES)) {
    const give = dial(binding, address, socket, {
      met(link) {
        tries.delete(give)
        end()
        onLink(link)
      },
      failed() {
        tries.delete(give)
        if (!tries.size) {
          fail()
        }
      }
    })
    tries.add(give)
  }
  if (!tries.size) {
    // Not before the caller has what this returns.
    void Promise.resolve().then(fail)
  }
  return end
}

function dial(
  binding: RemoteBinding,
  address: string,
  open: Way['socket'],
  on: { met: (link: RemoteLink) => void; failed: () => void }
): () => void {
  const id = uuidV7()
  const { local, peer } = binding
  const noise = createNoise(binding, 'client', id)
  const socket = open(`ws://${address}`)
  let link: RemoteLink | undefined
  let closed = false
  let [sent, received] = [0, 0]
  let heard = Date.now()
  let watch: ReturnType<typeof setInterval> | undefined

  const close = (): void => {
    if (!closed) {
      closed = true
      clearInterval(watch)
      socket.close()
    }
  }
  const lost = (): void => {
    if (closed) {
      return
    }
    close()
    if (link) {
      link.onClose()
    } else {
      on.failed()
    }
  }
  const say = (type: string, payload: Record<string, unknown>): void =>
    socket.send(encodeFrame(type, payload, initialLimits))

  function hear(text: string): void {
    const { type, payload } = decodeFrame(text, initialLimits)
    heard = Date.now()
    if (type === 'ping') {
      return say('pong', { nonce: payload.nonce })
    }
    if (type === 'pong') {
      return
    }
    if (payload.connectionId !== id) {
      throw new Error('It is about another connection')
    }
    if (type === 'direct.ready' && !link) {
      noise.read(decodeBase64Url(String(payload.data)))
      link = {
        path: 'direct',
        close,
        onClose: () => {},
        onData: () => {},
        send(packet) {
          if (closed) {
            throw new Error('Remote link closed')
          }
          const ciphertext = encodeBase64Url(noise.encrypt(packet))
          say('relay', { connectionId: id, targetDeviceId: peer.deviceId, counter: sent++, ciphertext })
        }
      }
      watch = setInterval(() => Date.now() - heard > SILENCE_MS && lost(), 5000)
      return on.met(link)
    }
    const inTurn =
      type === 'relay' && payload.targetDeviceId === local.deviceId && payload.counter === received++
    if (!link || !inTurn) {
      throw new Error('It is out of turn')
    }
    link.onData(noise.decrypt(decodeBase64Url(String(payload.ciphertext))))
  }

  socket.onOpen = () => {
    say('direct.hello', {
      connectionId: id,
      hostDeviceId: peer.deviceId,
      clientDeviceId: local.deviceId,
      data: encodeBase64Url(noise.write())
    })
  }
  socket.onText = (text) => {
    if (closed) {
      return
    }
    try {
      hear(text)
    } catch {
      lost()
    }
  }
  socket.onClose = lost
  return close
}
