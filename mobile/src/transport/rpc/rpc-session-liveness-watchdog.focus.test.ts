import { describe, expect, it, vi } from 'vitest'
import {
  DECISIVE_PROBE_TIMEOUT_MS,
  REMOTE_RESUME_PROBE_TIMEOUT_MS,
  RpcSessionLivenessWatchdog,
  type RpcSessionIdentity
} from './rpc-session-liveness-watchdog'

it('requires consecutive remote probe failures after a late authenticated reply', () => {
  vi.useFakeTimers()
  const session: RpcSessionIdentity = {}
  const sent: string[] = []
  let disconnected = false
  const watchdog = new RpcSessionLivenessWatchdog({
    transport: 'remote',
    sendProbe: (_, id) => {
      sent.push(id)
      return true
    },
    terminate: () => {
      disconnected = true
    }
  })
  try {
    watchdog.start(session)
    watchdog.probeNow(session, DECISIVE_PROBE_TIMEOUT_MS)
    vi.advanceTimersByTime(5_000)
    watchdog.noteAuthenticatedInbound(session)
    watchdog.noteProbeReply(session, sent[0]!)
    // Count both silent windows from the authenticated frame, not from the earlier probe.
    vi.advanceTimersByTime(2 * DECISIVE_PROBE_TIMEOUT_MS - 1)
    expect(disconnected).toBe(false)
    vi.advanceTimersByTime(1)
    expect(disconnected).toBe(true)
  } finally {
    watchdog.stop(session)
    vi.useRealTimers()
  }
})

it('terminates a dead retained remote session after a single fast app-resume probe window instead of 8s', () => {
  vi.useFakeTimers()
  const session: RpcSessionIdentity = {}
  const sent: string[] = []
  let disconnected = false
  const watchdog = new RpcSessionLivenessWatchdog({
    transport: 'remote',
    sendProbe: (_, id) => {
      sent.push(id)
      return true
    },
    terminate: () => {
      disconnected = true
    }
  })
  try {
    watchdog.start(session)
    watchdog.probeAfterBackground(session, REMOTE_RESUME_PROBE_TIMEOUT_MS, 1)
    expect(sent).toHaveLength(1)
    vi.advanceTimersByTime(REMOTE_RESUME_PROBE_TIMEOUT_MS - 1)
    expect(disconnected).toBe(false)
    vi.advanceTimersByTime(1)
    expect(disconnected).toBe(true)
  } finally {
    watchdog.stop(session)
    vi.useRealTimers()
  }
})

describe('RpcSessionLivenessWatchdog voluntary focus probe recency', () => {
  it('skips non-decisive focus probes within voluntaryProbeMinIntervalMs of inbound traffic, while preserving decisive and post-background probes', () => {
    let now = 10_000
    const sent: string[] = []
    const session: RpcSessionIdentity = {}
    const watchdog = new RpcSessionLivenessWatchdog({
      transport: 'direct',
      idleProbeMs: null,
      voluntaryProbeMinIntervalMs: 10_000,
      now: () => now,
      sendProbe: (_identity, id) => {
        sent.push(id)
        return true
      },
      terminate: () => {}
    })

    watchdog.start(session)

    // Focus right after auth/inbound skips probing.
    now = 12_000
    watchdog.probeNow(session)
    expect(sent).toHaveLength(0)

    // Fresh inbound traffic resets the recency window.
    watchdog.noteAuthenticatedInbound(session)
    now = 21_999
    watchdog.probeNow(session)
    expect(sent).toHaveLength(0)

    // Once quiet for voluntaryProbeMinIntervalMs, focus probes again.
    now = 22_000
    watchdog.probeNow(session)
    expect(sent).toHaveLength(1)
    watchdog.noteProbeReply(session, sent[0]!)
    watchdog.noteAuthenticatedInbound(session)

    // Decisive network-change probe is NOT skipped by recent inbound traffic.
    now = 22_500
    watchdog.probeNow(session, DECISIVE_PROBE_TIMEOUT_MS)
    expect(sent).toHaveLength(2)
    watchdog.noteProbeReply(session, sent[1]!)
    watchdog.noteAuthenticatedInbound(session)

    // Post-background probe is NOT skipped by recent inbound traffic.
    now = 22_600
    watchdog.probeAfterBackground(session, DECISIVE_PROBE_TIMEOUT_MS)
    expect(sent).toHaveLength(3)
    watchdog.noteProbeReply(session, sent[2]!)

    // Backward wall-clock jump fails safe and probes instead of suppressing.
    now = 1_000
    watchdog.probeNow(session)
    expect(sent).toHaveLength(4)

    watchdog.stop(session)
  })
})
