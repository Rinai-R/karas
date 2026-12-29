import type { CandidateKind, RemoteDiagnostics } from './diagnostics'

function candidateKind(candidate: unknown): CandidateKind {
  if (candidate && typeof candidate === 'object' && 'candidateType' in candidate) {
    const kind = candidate.candidateType
    if (kind === 'relay' || kind === 'srflx' || kind === 'host' || kind === 'prflx') {
      return kind
    }
  }
  return 'unknown'
}

export function nominatedPath(report: unknown, diagnose?: RemoteDiagnostics): 'p2p' | 'turn' {
  if (!(report instanceof Map)) {
    throw new Error('Invalid ICE stats')
  }
  const stats: Map<unknown, unknown> = report
  let selected: unknown
  let nominated: unknown
  for (const entry of stats.values()) {
    if (!entry || typeof entry !== 'object' || !('type' in entry)) {
      continue
    }
    if (entry.type === 'transport') {
      if ('selectedCandidatePairId' in entry) {
        selected = stats.get(entry.selectedCandidatePairId)
      }
    } else if (entry.type === 'candidate-pair' && 'nominated' in entry && entry.nominated) {
      nominated ??= entry
    }
  }
  // ICE can nominate several pairs. Only the transport tells us which one carries traffic.
  const pair = selected ?? nominated
  if (
    pair &&
    typeof pair === 'object' &&
    'localCandidateId' in pair &&
    'remoteCandidateId' in pair
  ) {
    const local = candidateKind(stats.get(pair.localCandidateId))
    const remote = candidateKind(stats.get(pair.remoteCandidateId))
    diagnose?.({ event: 'pair', local, remote })
    if (local === 'relay' || remote === 'relay') {
      return 'turn'
    }
    if (local !== 'unknown' && remote !== 'unknown') {
      return 'p2p'
    }
  }
  throw new Error('No nominated ICE pair')
}
