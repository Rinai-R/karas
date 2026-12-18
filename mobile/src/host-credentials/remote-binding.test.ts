import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  deleteRemoteBinding,
  readRemoteBinding,
  saveRemoteTokens,
  writeRemoteBinding
} from './remote-binding'

const entries = new Map<string, string>()
vi.mock('./pairing-keychain', () => ({
  readPairingKeychainItem: async (key: string) => entries.get(key) ?? null,
  writePairingKeychainItem: async (key: string, raw: string) => {
    entries.set(key, raw)
  },
  deletePairingKeychainItem: async (key: string) => {
    entries.delete(key)
  }
}))
vi.mock('../host-catalog/host-list-mutation-queue', () => ({
  enqueueHostListMutation: (work: () => Promise<void>) => work()
}))

const host = { id: 'one', publicKeyB64: 'desktop' }
vi.mock('../host-catalog/host-metadata-store', () => ({
  readStoredHostProfilesForMutation: async () => [{ ...host, remoteAccess: true }]
}))
const binding = {
  server: 'https://example.com',
  local: { deviceId: 'phone', identityKey: 'local', privateKey: 'key' },
  peer: { deviceId: 'desktop', identityKey: 'peer' },
  tokens: {
    accessToken: 'access',
    accessTokenExpiresAt: 1,
    refreshToken: 'refresh',
    refreshTokenExpiresAt: 5
  }
}

describe('remote pairing credentials', () => {
  beforeEach(() => entries.clear())

  it('pins the desktop key and saves only binding fields when rotating tokens', async () => {
    const extra = { ...binding, ticket: 'scan secret' }
    await writeRemoteBinding(host, extra)
    expect(Array.from(entries.values()).join('')).not.toContain('scan secret')
    await expect(readRemoteBinding({ ...host, publicKeyB64: 'other' })).rejects.toThrow(
      'unavailable'
    )
    const tokens = { ...binding.tokens, refreshToken: 'rotated' }
    await saveRemoteTokens(host, 'phone', tokens)
    expect(await readRemoteBinding(host)).toEqual({ ...binding, tokens })
  })

  it('rejects stale refreshes after re-pair and never recreates a deleted record', async () => {
    const newer = { ...binding, local: { ...binding.local, deviceId: 'new' } }
    await writeRemoteBinding(host, newer)
    await expect(saveRemoteTokens(host, 'phone', binding.tokens)).rejects.toThrow('changed')
    expect(await readRemoteBinding(host)).toEqual(newer)
    await deleteRemoteBinding(host.id)
    await expect(saveRemoteTokens(host, 'new', binding.tokens)).rejects.toThrow('unavailable')
    expect(entries.size).toBe(0)
  })
})
