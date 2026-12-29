import type { RemotePath } from './contract'

// Only protocol enums and measurements cross this boundary. Never forward an SDP,
// candidate address, WebSocket reason, exception message or raw stats object.
export type CandidateKind = 'host' | 'srflx' | 'prflx' | 'relay' | 'unknown'
export type CloseSource =
  | 'local-timeout'
  | 'remote-close'
  | 'ice-failed'
  | 'control-lost'
  | 'app-background'
  | 'local-close'
  | 'channel-error'
  | 'buffer-full'
  | 'negotiation-failed'
  | 'auth-rejected'

export type RemoteDiagnostic =
  | {
      event: 'turn'
      state:
        | 'allocated'
        | 'refreshed'
        | 'failed'
        | 'expired'
        | 'permission-failed'
        | 'channel-failed'
      lifetimeSeconds?: number
    }
  | { event: 'ice' | 'connection' | 'dtls'; state: ReturnType<typeof peerState> }
  | { event: 'pair'; local: CandidateKind; remote: CandidateKind }
  | { event: 'channel'; state: 'open' | 'closed'; reason?: CloseSource; bufferedAmount: number }
  | { event: 'heartbeat'; missed: number; rttMs?: number; intervalMs: number }
  | { event: 'control'; state: 'ready' | 'closed'; reason?: CloseSource; closeCode?: number }
  | { event: 'link'; state: 'connected'; path: RemotePath; reconnectMs?: number }
  | { event: 'link'; state: 'closed'; reason: CloseSource }
  | { event: 'retry'; delayMs: number }
  | { event: 'suspended'; reason: 'app-background' }

export type RemoteDiagnostics = (entry: RemoteDiagnostic & { elapsedMs?: number }) => void

export function peerState(
  value: unknown
):
  | 'new'
  | 'checking'
  | 'connecting'
  | 'connected'
  | 'completed'
  | 'disconnected'
  | 'failed'
  | 'closed'
  | 'unknown' {
  switch (value) {
    case 'new':
    case 'checking':
    case 'connecting':
    case 'connected':
    case 'completed':
    case 'disconnected':
    case 'failed':
    case 'closed':
      return value
    default:
      return 'unknown'
  }
}

// A host control can outlive several links. A phone endpoint can outlive several control sockets.
export function recoveryDiagnostics(sink: RemoteDiagnostics): RemoteDiagnostics {
  let lostAt: number | undefined
  let connected = false
  let cause: CloseSource | undefined
  return (entry) => {
    if (entry.event === 'link' && entry.state === 'connected') {
      connected = true
      cause = undefined
      sink(lostAt === undefined ? entry : { ...entry, reconnectMs: Date.now() - lostAt })
      lostAt = undefined
      return
    }
    // A lost control socket closes its link and channel synchronously. Conversely,
    // an ICE failure tears down the link first. Keep the first cause on all three.
    if ('reason' in entry && entry.reason) {
      cause ??= entry.reason
      if (entry.event === 'link' && connected) {
        connected = false
        lostAt = Date.now()
      }
      if (entry.event !== 'suspended') {
        sink({ ...entry, reason: cause })
        return
      }
    } else if (entry.event === 'control' || entry.event === 'channel') {
      cause = undefined
    }
    sink(entry)
  }
}

export function timedDiagnostics(sink?: RemoteDiagnostics): RemoteDiagnostics | undefined {
  if (!sink) {
    return undefined
  }
  const start = Date.now()
  return (entry) => sink({ elapsedMs: Date.now() - start, ...entry })
}
