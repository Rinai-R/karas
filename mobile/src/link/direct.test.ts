import { x25519 } from '@noble/curves/ed25519'
import { afterEach, expect, it, vi } from 'vitest'
import type { RemoteBinding, RemoteControlSocket, RemoteLink } from './contract'
import { decodeFrame, encodeFrame, initialLimits } from './control-protocol'
import { openDirect } from './direct'
import { createNoise } from './noise'
import { decodeBase64Url, encodeBase64Url } from './pairing-encoding'

const device = (deviceId: string) => {
  const secret = x25519.utils.randomPrivateKey()
  return {
    deviceId,
    identityKey: encodeBase64Url(x25519.getPublicKey(secret)),
    privateKey: encodeBase64Url(secret)
  }
}
const [mac, phone, other] = [device('mac'), device('phone'), device('mac')]
const pair = (local: typeof mac, peer: typeof mac): RemoteBinding => ({
  server: 'https://relay.example.com',
  local,
  peer: { deviceId: peer.deviceId, identityKey: peer.identityKey },
  tokens: { accessToken: '', accessTokenExpiresAt: 0, refreshToken: '', refreshTokenExpiresAt: 0 }
})

/** A network on which `computers` answer at their addresses, and nothing else does. */
function network(computers: Record<string, typeof mac>) {
  const heard: string[] = []
  const calls: string[] = []
  let tell = (_text: string): void => {}
  const socket = (url: string): RemoteControlSocket => {
    const address = url.replace('ws://', '')
    calls.push(address)
    const own = computers[address]
    let noise: ReturnType<typeof createNoise>
    let id = ''
    let counter = 0
    const ends: RemoteControlSocket = {
      onOpen: () => {},
      onText: () => {},
      onClose: () => {},
      close: () => calls.push(`closed ${address}`),
      send(text) {
        const { type, payload } = decodeFrame(text, initialLimits)
        if (type === 'direct.hello') {
          id = String(payload.connectionId)
          noise = createNoise(pair(own!, phone), 'host', id)
          try {
            noise.read(decodeBase64Url(String(payload.data)))
          } catch {
            return ends.onClose()
          }
          tell = (words) => {
            const ciphertext = encodeBase64Url(noise.encrypt(new TextEncoder().encode(words)))
            const said = { connectionId: id, targetDeviceId: 'phone', counter: counter++, ciphertext }
            ends.onText(encodeFrame('relay', said, initialLimits))
          }
          const data = encodeBase64Url(noise.write())
          ends.onText(encodeFrame('direct.ready', { connectionId: id, data }, initialLimits))
        } else if (type === 'relay') {
          heard.push(new TextDecoder().decode(noise.decrypt(decodeBase64Url(String(payload.ciphertext)))))
        }
      }
    }
    setTimeout(() => (own ? ends.onOpen() : undefined))
    return ends
  }
  return { socket, heard, calls, tell: (words: string) => tell(words) }
}

afterEach(() => void vi.useRealTimers())

it('talks to the paired computer at whichever address leads there', async () => {
  vi.useFakeTimers()
  const net = network({ '10.0.0.2:1': mac })
  const said: string[] = []
  let link: RemoteLink | undefined
  const lost = vi.fn()
  openDirect({
    binding: pair(phone, mac),
    addresses: ['192.168.9.9:1', '10.0.0.2:1'],
    within: 5000,
    socket: net.socket,
    onLink: (found) => (link = found),
    onFail: lost
  })
  await vi.advanceTimersByTimeAsync(10)
  expect(link?.path).toBe('direct')
  expect(net.calls).toContain('closed 192.168.9.9:1')
  link!.onData = (data) => said.push(new TextDecoder().decode(data))
  link!.onClose = lost
  link!.send(new TextEncoder().encode('hi'))
  net.tell('hello')
  expect([net.heard, said]).toEqual([['hi'], ['hello']])
  // Its deadline has nothing to do with it anymore, but silence has.
  await vi.advanceTimersByTimeAsync(20_000)
  expect(lost).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(30_000)
  expect(lost).toHaveBeenCalledOnce()
})

it('gives up where another computer answers, or none', async () => {
  vi.useFakeTimers()
  const met = vi.fn()
  for (const [computers, wait] of [[{ 'a:1': other }, 10], [{}, 5000]] as const) {
    const failed = vi.fn()
    const net = network(computers)
    openDirect({ binding: pair(phone, mac), addresses: ['a:1'], within: 5000, socket: net.socket, onLink: met, onFail: failed })
    await vi.advanceTimersByTimeAsync(wait)
    expect(failed).toHaveBeenCalledOnce()
  }
  expect(met).not.toHaveBeenCalled()
})
