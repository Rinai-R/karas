import type { RemotePath } from './contract'

export type RemoteCommand =
  | { type: 'status' }
  | { type: 'start'; server: string }
  | { type: 'confirm'; code: string }
  | { type: 'cancel' }
  | { type: 'disconnect' }

export type RemoteStatus = {
  state: 'idle' | 'pairing' | 'connecting' | 'online' | 'connected' | 'error'
  server: string
  path?: 'lan' | RemotePath
  pairingUrl?: string
  qrDataUrl?: string
  expiresAt?: number
  error?: string
}
