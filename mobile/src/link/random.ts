import { getRandomValues } from 'expo-crypto'

// Hermes has no random numbers of its own that keys could be made from.
globalThis.crypto ??= { getRandomValues } as unknown as Crypto
