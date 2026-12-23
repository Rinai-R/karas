import { createCipheriv, createDecipheriv, hkdfSync, randomBytes } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import type { ProgramHandover } from './session'

// A live host transfer keeps the same PTY. Never put its signing token in the bundle.
export async function programTransferKey(path: string): Promise<Buffer> {
  const secret = (await readFile(path, 'utf8')).trim()
  if (!secret) {
    throw new Error('Missing terminal host credentials')
  }
  return Buffer.from(hkdfSync('sha256', secret, '', 'terminal-program-handover-v1', 32))
}

export function sealProgram(state: ProgramHandover, key: Buffer, incarnation: string): string {
  const iv = randomBytes(12)
  const cipher = createCipheriv('aes-256-gcm', key, iv)
  cipher.setAAD(Buffer.from(incarnation))
  const payload = Buffer.concat([cipher.update(JSON.stringify(state), 'utf8'), cipher.final()])
  return Buffer.concat([iv, cipher.getAuthTag(), payload]).toString('base64')
}

export function unsealProgram(
  value: string,
  key: Buffer | undefined,
  incarnation: string
): ProgramHandover {
  if (!key) {
    throw new Error('Missing program handover key')
  }
  const data = Buffer.from(value, 'base64')
  const decipher = createDecipheriv('aes-256-gcm', key, data.subarray(0, 12))
  decipher.setAAD(Buffer.from(incarnation))
  decipher.setAuthTag(data.subarray(12, 28))
  return JSON.parse(
    Buffer.concat([decipher.update(data.subarray(28)), decipher.final()]).toString('utf8')
  )
}
