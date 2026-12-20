import { z } from 'zod'
import type {
  RemoteBinding,
  RemoteTokens
} from '../../../src/shared/remote-runtime/remote-link/contract'
import { validateRemoteServer } from '../../../src/shared/remote-runtime/remote-link/server'
import type { HostProfile } from '../host-catalog/host-profile'
import { enqueueHostListMutation } from '../host-catalog/host-list-mutation-queue'
import { readStoredHostProfilesForMutation } from '../host-catalog/host-metadata-store'
import {
  deletePairingKeychainItem,
  readPairingKeychainItem,
  writePairingKeychainItem
} from './pairing-keychain'

type HostKey = Pick<HostProfile, 'id' | 'publicKeyB64'>
const key = (hostId: string) => 'karas.remote-link.' + hostId
const text = z.string().min(1)
const peer = z.object({ deviceId: text, identityKey: text })
const record = z.object({
  publicKeyB64: text,
  binding: z.object({
    server: text,
    peer,
    local: peer.extend({ privateKey: text }),
    tokens: z.object({
      accessToken: text,
      refreshToken: text,
      accessTokenExpiresAt: z.number(),
      refreshTokenExpiresAt: z.number()
    })
  })
})

export async function readRemoteBinding(
  host: HostKey,
  signal?: AbortSignal
): Promise<RemoteBinding> {
  const raw = await readPairingKeychainItem(key(host.id), signal)
  const saved = raw && record.safeParse(JSON.parse(raw))
  if (!saved || !saved.success || saved.data.publicKeyB64 !== host.publicKeyB64) {
    throw new Error('Remote credential unavailable for this computer')
  }
  const binding = saved.data.binding
  binding.server = validateRemoteServer(binding.server)
  return binding
}

// Called inside the same serialized mutation that publishes the paired host.
export function writeRemoteBinding(host: HostKey, binding: RemoteBinding): Promise<void> {
  const saved = record.parse({ publicKeyB64: host.publicKeyB64, binding })
  return writePairingKeychainItem(key(host.id), JSON.stringify(saved))
}

export function saveRemoteTokens(
  host: HostKey,
  deviceId: string,
  tokens: RemoteTokens
): Promise<void> {
  return enqueueHostListMutation(async () => {
    const hosts = await readStoredHostProfilesForMutation()
    if (
      !hosts.some(
        (row) => row.id === host.id && row.publicKeyB64 === host.publicKeyB64 && row.remoteAccess
      )
    ) {
      throw new Error('Remote pairing removed')
    }
    const binding = await readRemoteBinding(host)
    // Refresh may finish after removal or a new pairing with the same desktop key.
    if (binding.local.deviceId !== deviceId) {
      throw new Error('Remote pairing changed')
    }
    await writeRemoteBinding(host, { ...binding, tokens })
  })
}

export function deleteRemoteBinding(hostId: string): Promise<void> {
  return deletePairingKeychainItem(key(hostId))
}
