import {
  resolveAgentStatusBinding,
  type AgentStatusRuntimeEnrichment,
  type ObservedAgentStatusPaneIdentity
} from '../../../ipc/agent-hooks/agent-status-ipc-boundary'
import type { EnrichedAgentHookEventPayload } from '../../../agent-hooks/server/server-types'

type StartupStatusHookSource = {
  subscribeEnrichedStatus: (
    listener: (enriched: EnrichedAgentHookEventPayload) => void
  ) => () => void
}

/** Bounded like the hook server's own per-pane maps; eviction only degrades a row to `unobserved`. */
const MAX_OBSERVED_PANES = 1024

const UNOBSERVED: ObservedAgentStatusPaneIdentity = { kind: 'unobserved' }

/** Capture identity at observation: later fleet snapshots must not reattribute old rows to a new process/dispatch. */
export class AgentStatusObservedPaneIdentities {
  private readonly byPaneKey = new Map<string, ObservedAgentStatusPaneIdentity>()

  /** Unknown identity cannot invalidate the last observed identity. */
  record(paneKey: string, identity: ObservedAgentStatusPaneIdentity): void {
    if (identity.kind === 'unobserved') {
      return
    }
    this.byPaneKey.delete(paneKey)
    this.byPaneKey.set(paneKey, identity)
    while (this.byPaneKey.size > MAX_OBSERVED_PANES) {
      const oldest = this.byPaneKey.keys().next().value
      if (typeof oldest !== 'string') {
        break
      }
      this.byPaneKey.delete(oldest)
    }
  }

  read(paneKey: string): ObservedAgentStatusPaneIdentity {
    return this.byPaneKey.get(paneKey) ?? UNOBSERVED
  }
}

/** Resolve panes seen during startup once PTY recovery restores the runtime identities. */
export class AgentStatusObservedPaneIdentityCapture {
  private readonly pending = new Set<string>()
  private runtime: AgentStatusRuntimeEnrichment | null = null

  constructor(private readonly identities: AgentStatusObservedPaneIdentities) {}

  subscribe(hookServer: StartupStatusHookSource): () => void {
    return hookServer.subscribeEnrichedStatus(({ paneKey }) => {
      if (this.runtime) {
        recordPaneIdentity(this.identities, paneKey, this.runtime)
        return
      }
      this.pending.delete(paneKey)
      this.pending.add(paneKey)
      if (this.pending.size > MAX_OBSERVED_PANES) {
        const oldest = this.pending.values().next().value
        if (oldest !== undefined) {
          this.pending.delete(oldest)
        }
      }
    })
  }

  attach(runtime: AgentStatusRuntimeEnrichment): void {
    this.runtime = runtime
    for (const paneKey of this.pending) {
      recordPaneIdentity(this.identities, paneKey, runtime)
    }
    this.pending.clear()
  }
}

export function recordObservedAgentStatusPaneIdentity(
  identities: AgentStatusObservedPaneIdentities,
  event: EnrichedAgentHookEventPayload,
  runtime: AgentStatusRuntimeEnrichment | undefined
): void {
  recordPaneIdentity(identities, event.paneKey, runtime)
}

function recordPaneIdentity(
  identities: AgentStatusObservedPaneIdentities,
  paneKey: string,
  runtime: AgentStatusRuntimeEnrichment | undefined
): void {
  const binding = resolveAgentStatusBinding(paneKey, runtime)
  identities.record(
    paneKey,
    binding.kind === 'unresolved'
      ? UNOBSERVED
      : {
          kind: 'observed',
          terminalHandle: binding.terminalHandle,
          processIncarnation: binding.processIncarnation,
          dispatchId: binding.kind === 'worker' ? binding.dispatchId : null
        }
  )
}
