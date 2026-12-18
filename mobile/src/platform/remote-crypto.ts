import { getRandomValues, randomUUID } from 'expo-crypto'

// Some Hermes versions expose only part of Web Crypto. Keep any platform implementations.
if (!globalThis.crypto) {
  Object.defineProperty(globalThis, 'crypto', {
    value: { getRandomValues, randomUUID },
    configurable: true
  })
} else {
  if (!globalThis.crypto.getRandomValues) {
    Object.assign(globalThis.crypto, { getRandomValues })
  }
  if (!globalThis.crypto.randomUUID) {
    Object.assign(globalThis.crypto, { randomUUID })
  }
}
