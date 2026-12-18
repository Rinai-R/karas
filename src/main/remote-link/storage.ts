import { readFile, rm } from 'node:fs/promises'
import { lazyZodSchema } from '../../shared/schema/lazy-zod-schema'
import * as z from 'zod'
import { getSecretStore } from '../../shared/secure-storage/secret-store'
import { withTimeoutResult } from '../../shared/concurrency/promise-timeout-fallback'
import type { RemoteBinding } from '../../shared/remote-runtime/remote-link/contract'
import { validateRemoteServer } from '../../shared/remote-runtime/remote-link/server'
import { inCredentialFileOrder, stageCredentialFile } from '../credentials/credential-file-io'

export type SavedRemoteHost = { deviceId: string; binding: RemoteBinding }
export type RemoteHostStorage = {
  load(): SavedRemoteHost | null | Promise<SavedRemoteHost | null>
  save(value: SavedRemoteHost): void | Promise<void>
  clear(): void | Promise<void>
  checkAvailable?(): Promise<void>
}

const savedHost = lazyZodSchema(() => {
  const required = z.string().min(1)
  const peer = z.object({ deviceId: required, identityKey: required })
  return z.object({
    deviceId: z.uuid(),
    binding: z.object({
      server: required.transform(validateRemoteServer),
      local: peer.extend({ privateKey: required }),
      peer,
      tokens: z.object({
        accessToken: required,
        refreshToken: required,
        accessTokenExpiresAt: z.number(),
        refreshTokenExpiresAt: z.number()
      })
    })
  })
})

async function keychainResult<T>(operation: Promise<T>): Promise<T> {
  const result = await withTimeoutResult(operation, 10_000)
  if (!result.ok) {
    throw new Error('Keychain unavailable')
  }
  return result.value
}

export function remoteHostStorage(path: string, secrets = getSecretStore()): RemoteHostStorage {
  const protection = secrets.asyncProtection
  async function checkAvailable(): Promise<void> {
    if (secrets.mockKeychain?.()) {
      throw new Error('Keychain unavailable')
    }
    const protectedStore = protection
      ? await keychainResult(protection.isProtectedAsync())
      : secrets.describeSealing?.().kind === 'os-keychain'
    if (!protectedStore) {
      throw new Error('Keychain unavailable')
    }
  }
  return {
    checkAvailable,
    load: () =>
      inCredentialFileOrder(path, async () => {
        let data: Buffer
        try {
          data = await readFile(path)
        } catch (error) {
          if (error instanceof Error && 'code' in error && error.code === 'ENOENT') {
            return null
          }
          throw error
        }
        await checkAvailable()
        const text = protection
          ? await keychainResult(protection.unsealAsync(data))
          : secrets.decryptString(data)
        return savedHost.parse(JSON.parse(text))
      }),
    save: (value) =>
      inCredentialFileOrder(path, async () => {
        await checkAvailable()
        const text = JSON.stringify(savedHost.parse(value))
        const encrypted = protection
          ? await keychainResult(protection.sealAsync(text))
          : secrets.encryptString(text)
        if (!encrypted.length) {
          throw new Error('Failed to seal remote device')
        }
        await stageCredentialFile(path, encrypted, {
          durable: true,
          requirePrivateWindowsFile: true
        })
      }),
    clear: () => inCredentialFileOrder(path, () => rm(path, { force: true }))
  }
}
