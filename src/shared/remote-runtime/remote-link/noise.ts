import {
  NqHandshake,
  chachaPoly,
  noiseIk,
  sha256H,
  type TransportState
} from '@lukeburns/clatterjs'
import { equalBytes } from '@noble/curves/abstract/utils'
import type { RemoteBinding } from './contract'
import { decodeBase64Url } from './pairing-encoding'

function key(value: string): Uint8Array {
  const bytes = decodeBase64Url(value)
  if (bytes.length !== 32) {
    throw new Error('INVALID_REMOTE_KEY')
  }
  return bytes
}

/** Bind both static identities and this signaling session into the IK transcript. */
export function createNoise(binding: RemoteBinding, role: 'host' | 'client', connectionId: string) {
  const { local, peer } = binding
  const initiator = role === 'client'
  const host = initiator ? peer : local
  const client = initiator ? local : peer
  if (
    [connectionId, host.deviceId, client.deviceId].some((value) => !value || value.includes('\0'))
  ) {
    throw new Error('INVALID_CONNECTION_ID')
  }
  const remote = key(peer.identityKey)
  const prologue = new TextEncoder().encode(
    `DSH-REMOTE\0v=1\0connection=${connectionId}\0host=${host.deviceId}\0client=${client.deviceId}`
  )
  let handshake: NqHandshake | undefined = new NqHandshake(noiseIk(), {
    prologue,
    initiator,
    s: { publicKey: key(local.identityKey), secretKey: key(local.privateKey) },
    ...(initiator ? { rs: remote } : {}),
    cipher: chachaPoly,
    hash: sha256H,
    rng: (length) => crypto.getRandomValues(new Uint8Array(length))
  })
  let transport: TransportState | undefined

  function step(writing: boolean): NqHandshake {
    if (!handshake || handshake.isWriteTurn() !== writing) {
      throw new Error('INVALID_HANDSHAKE')
    }
    return handshake
  }
  function complete(state: NqHandshake): void {
    if (!state.isFinished()) {
      return
    }
    transport = state.finalize()
    handshake = undefined
  }
  function ready(): TransportState {
    if (!transport) {
      throw new Error('HANDSHAKE_REQUIRED')
    }
    return transport
  }
  return {
    write(): Uint8Array {
      const state = step(true)
      const frame = new Uint8Array(state.getNextMessageOverhead())
      state.writeMessage(new Uint8Array(0), frame)
      complete(state)
      return frame
    },
    read(bytes: Uint8Array): void {
      const state = step(false)
      handshake = undefined
      if (bytes.length !== state.getNextMessageOverhead()) {
        throw new Error('INVALID_HANDSHAKE')
      }
      state.readMessage(bytes, new Uint8Array(bytes.length))
      const presented = state.getRemoteStatic()
      if (!presented || !equalBytes(presented, remote)) {
        throw new Error('PEER_IDENTITY_MISMATCH')
      }
      handshake = state
      complete(state)
    },
    encrypt: (bytes: Uint8Array) => ready().sendVec(bytes),
    decrypt: (bytes: Uint8Array) => ready().receiveVec(bytes)
  }
}
