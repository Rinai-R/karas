export function nominatedPath(report: unknown): 'p2p' | 'turn' {
  if (!(report instanceof Map)) {
    throw new Error('Invalid ICE stats')
  }
  const stats: Map<unknown, unknown> = report
  for (const entry of stats.values()) {
    if (!entry || typeof entry !== 'object' || !('type' in entry)) {
      continue
    }
    const pair =
      entry.type === 'transport' && 'selectedCandidatePairId' in entry
        ? stats.get(entry.selectedCandidatePairId)
        : entry.type === 'candidate-pair' && 'nominated' in entry && entry.nominated
          ? entry
          : null
    if (
      !pair ||
      typeof pair !== 'object' ||
      !('localCandidateId' in pair) ||
      !('remoteCandidateId' in pair)
    ) {
      continue
    }
    const candidates = [stats.get(pair.localCandidateId), stats.get(pair.remoteCandidateId)]
    if (
      candidates.some(
        (item) =>
          item &&
          typeof item === 'object' &&
          'candidateType' in item &&
          item.candidateType === 'relay'
      )
    ) {
      return 'turn'
    }
    if (candidates.every((item) => item && typeof item === 'object' && 'candidateType' in item)) {
      return 'p2p'
    }
  }
  throw new Error('No nominated ICE pair')
}
