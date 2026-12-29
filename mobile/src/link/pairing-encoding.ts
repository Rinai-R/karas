import { bytesToHex } from '@noble/hashes/utils'

// The shared remote client protocol has its own version across desktop and mobile.
export const clientVersion = '1.0.0'

export function uuidV7(): string {
  const timestamp = Date.now().toString(16).padStart(12, '0')
  const random = crypto.getRandomValues(new Uint8Array(10))
  random[2] = 0x80 | (random[2] & 0x3f)
  const hex = bytesToHex(random)
  return `${timestamp.slice(0, 8)}-${timestamp.slice(8)}-7${hex.slice(1, 4)}-${hex.slice(4, 8)}-${hex.slice(8)}`
}

export function encodeBase64Url(bytes: Uint8Array): string {
  // Stay below Hermes' argument limit, including for encrypted relay packets.
  let binary = ''
  for (let start = 0; start < bytes.length; start += 4096) {
    binary += String.fromCharCode(...bytes.subarray(start, start + 4096))
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

export function decodeBase64Url(value: string): Uint8Array {
  const remainder = value.length % 4
  if (
    /[^A-Za-z0-9_-]/.test(value) ||
    remainder === 1 ||
    (remainder === 2 && !/[AQgw]$/.test(value)) ||
    (remainder === 3 && !/[AEIMQUYcgkosw048]$/.test(value))
  ) {
    throw new Error('Invalid remote encoding')
  }
  const base64 = value.replace(/-/g, '+').replace(/_/g, '/')
  const binary = atob(base64.padEnd(Math.ceil(value.length / 4) * 4, '='))
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i)
  }
  return bytes
}
