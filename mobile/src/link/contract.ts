import type { RemoteDiagnostics } from './diagnostics'

export const DEFAULT_REMOTE_SERVER = 'https://dsh.r2049.cn'

export type RemotePath = 'p2p' | 'turn' | 'relay'
export type RemotePeer = { deviceId: string; identityKey: string }
export type RemoteIdentity = RemotePeer & { privateKey: string }
export type RemoteTokens = {
  accessToken: string
  accessTokenExpiresAt: number
  refreshToken: string
  refreshTokenExpiresAt: number
}
export type RemoteBinding = {
  server: string
  local: RemoteIdentity
  peer: RemotePeer
  tokens: RemoteTokens
}
export type RemoteInvite = {
  server: string
  ticket: string
  host: RemotePeer
  expiresAt: number
}
export type RemoteHostOffer = {
  invite: RemoteInvite
  identity: RemoteIdentity
  sessionId: string
  serverPublicKey: string
}

export type RemotePacket = string | Uint8Array
export type RemoteStream = {
  send(data: RemotePacket): void
  close(): void
  onData: (data: RemotePacket) => void
  /** `cut`: not because an end closed it, but because the connection is gone. */
  onClose: (cut?: boolean) => void
}
export type RemoteLink = {
  /** Through the relay, or beside it on the same network. */
  path: RemotePath | 'direct'
  send(data: Uint8Array): void
  close(): void
  onData: (data: Uint8Array) => void
  onClose: () => void
}
export type RemoteSignal = {
  type: 'signal.offer' | 'signal.answer' | 'signal.ice'
  payload: Record<string, unknown>
}
export type RemoteRtcFactory = (options: {
  diagnose?: RemoteDiagnostics
  role: 'host' | 'client'
  mode: 'p2p' | 'turn'
  iceServers: { urls: string[]; username?: string; credential?: string }[]
  signal: (frame: RemoteSignal) => void
  onOpen: (path?: 'p2p' | 'turn') => void
  onData: (bytes: Uint8Array) => void
  onClose: () => void
}) => {
  receive(signal: RemoteSignal): void
  healthy?(): boolean
  send(data: Uint8Array): void
  close(): void
}
export type RemoteControlSocket = {
  send(text: string): void
  close(): void
  onOpen: () => void
  onText: (text: string) => void
  onClose: (code?: number, reason?: string) => void
}
export type RemoteOptions = {
  diagnose?: RemoteDiagnostics
  binding: RemoteBinding
  role: 'host' | 'client'
  saveTokens: (tokens: RemoteTokens) => Promise<void>
  socket: (url: string) => RemoteControlSocket
  rtc?: RemoteRtcFactory
  dialDeadlineMs?: number
  onReady?: () => void
  onLink: (link: RemoteLink) => void
  onClose: (reason: string) => void
}
