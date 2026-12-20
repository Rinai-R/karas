/** D2c: only a confirmed stopped distro or changed boot/PID1 incarnation proves all old terminals exited. Failed/unreadable probes remain unverifiable, as with SSH silence. Bridge/holder exit codes trigger checks but never prove death: WSL exit 1 also means service hiccups and bridge exit 0 means socket close. */

export type WslLivenessTrigger =
  /** The held watch bridge or the holder `wsl.exe` exited with this code. */
  | { source: 'bridge' | 'holder'; code: number | null }
  /** A heartbeat, a power resume, or a retry: nothing exited, so re-check everything. */
  | { source: 'verify' }

export type WslLivenessEvidence = {
  trigger: WslLivenessTrigger
  /**
   * A `wsl --list --running` read, never a fail-closed list. Fresh, except that a heartbeat may take
   * a live watcher's output, or (while a held watch proves karasd) a settled list, from within the lease.
   */
  running: { status: 'confirmed'; running: boolean } | { status: 'unavailable' }
  /** Absent unless the distro was confirmed running; null when the guest could not answer. */
  identity?: { distroInstance: string; karasd: string | null } | null
  /** What the connection recorded when it last reached ready. */
  expected: { distroInstance: string | null; karasd: string | null }
  /** A fresh bridge to karasd's port, opened only when process identity cannot decide. */
  orcadPort?: 'ready' | 'refused' | 'unverifiable'
}

export type WslLivenessVerdict =
  /** Confirmed stopped: every terminal and process in it is `exited`. */
  | { kind: 'distro-stopped'; corroborated: boolean }
  /** Running, but a new incarnation: every process of the old one is `exited`. */
  | { kind: 'distro-restarted' }
  /** Distro running, karasd gone: relaunch, then let the census decide about terminals. */
  | { kind: 'karasd-exited' }
  | { kind: 'live' }
  | { kind: 'unverifiable'; reason: WslLivenessUnverifiableReason }

export type WslLivenessUnverifiableReason =
  | 'running-list-unavailable'
  | 'guest-unanswered'
  | 'karasd-unanswered'

/** What the classifier still needs before it can decide; the supervisor gathers it in order. */
export type WslLivenessNextProbe = 'identity' | 'karasd-port' | null

export function nextWslLivenessProbe(evidence: WslLivenessEvidence): WslLivenessNextProbe {
  if (evidence.running.status !== 'confirmed' || !evidence.running.running) {
    return null
  }
  if (evidence.identity === undefined) {
    return 'identity'
  }
  const { identity, expected } = evidence
  if (identity === null) {
    return null
  }
  if (expected.distroInstance !== null && identity.distroInstance !== expected.distroInstance) {
    return null
  }
  if (expected.karasd !== null) {
    return null
  }
  return evidence.orcadPort === undefined ? 'karasd-port' : null
}

export function classifyWslOrcadLiveness(evidence: WslLivenessEvidence): WslLivenessVerdict {
  const { running, trigger, expected } = evidence
  if (running.status !== 'confirmed') {
    return { kind: 'unverifiable', reason: 'running-list-unavailable' }
  }
  if (!running.running) {
    return {
      kind: 'distro-stopped',
      corroborated: trigger.source !== 'verify' && trigger.code !== null && trigger.code !== 0
    }
  }
  const identity = evidence.identity
  if (!identity) {
    return { kind: 'unverifiable', reason: 'guest-unanswered' }
  }
  if (expected.distroInstance !== null && identity.distroInstance !== expected.distroInstance) {
    return { kind: 'distro-restarted' }
  }
  if (expected.karasd !== null) {
    // Same pid and same start ticks in the same incarnation is the same process.
    return identity.karasd === expected.karasd ? { kind: 'live' } : { kind: 'karasd-exited' }
  }
  // No process identity to compare (no pid file): karasd's own port has to answer.
  if (evidence.orcadPort === 'ready') {
    return { kind: 'live' }
  }
  if (evidence.orcadPort === 'refused') {
    return { kind: 'karasd-exited' }
  }
  return { kind: 'unverifiable', reason: 'karasd-unanswered' }
}
