import type { AgentStatusEntry } from '../../../../../shared/agent-status/contracts/agent-status-types'
import type { PaneForegroundAgentEntry } from '../../../store/slices/agent-status/pane-authority/pane-foreground-agent'

export type PaneAgentSessionIdState = {
  agentStatusByPaneKey: ReadonlyMap<string, AgentStatusEntry | undefined>
  paneForegroundAgentByPaneKey: Record<string, PaneForegroundAgentEntry | undefined>
}

/** Resolves the provider session owned by one exact terminal pane, while its agent is still live. */
export function resolvePaneAgentSessionId(
  state: PaneAgentSessionIdState,
  paneKey: string
): string | null {
  if (state.paneForegroundAgentByPaneKey[paneKey]?.shellForeground === true) {
    return null
  }
  const live = state.agentStatusByPaneKey.get(paneKey)
  if (live && live.restoredUnconfirmed !== true) {
    return live.providerSession?.id ?? null
  }
  return null
}

/** A trusted live row must carry the host’s session ID stamp. */
export function canPaneOfferAgentId(state: PaneAgentSessionIdState, paneKey: string): boolean {
  if (state.paneForegroundAgentByPaneKey[paneKey]?.shellForeground === true) {
    return false
  }
  const live = state.agentStatusByPaneKey.get(paneKey)
  if (live && live.restoredUnconfirmed !== true) {
    // Null: the host can name it but its first link failed; the click retries there.
    return live.orcaSessionId !== undefined
  }
  return false
}
