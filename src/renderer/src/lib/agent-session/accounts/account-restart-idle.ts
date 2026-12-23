import type { AgentStatusEntry } from '../../../../../shared/agent-status/contracts/agent-status-types'
import { parsePaneKey } from '../../../../../shared/workspace-layout/stable-pane-id'
import { parseRemoteRuntimePtyId } from '../../../../../shared/remote-runtime/remote-runtime-pty-id'

export function toRuntimePtyId(ptyId: string): string {
  return parseRemoteRuntimePtyId(ptyId)?.handle ?? ptyId
}

export function getEntryTabId(entry: AgentStatusEntry): string | null {
  if (entry.tabId) {
    return entry.tabId
  }
  return parsePaneKey(entry.paneKey)?.tabId ?? null
}
// Why: provider done hooks can fire mid-Dispatch; only runtime-confirmed settlement permits a restart.
export const hasUnsettledOrUnknownDispatch = ({ orchestration }: AgentStatusEntry): boolean =>
  orchestration
    ? !['completed', 'failed', 'circuit_broken'].includes(orchestration.dispatchStatus ?? '')
    : false

export function latestFinite(...values: (number | undefined)[]): number | null {
  const finite = values.filter(
    (value): value is number => typeof value === 'number' && Number.isFinite(value)
  )
  return finite.length > 0 ? Math.max(...finite) : null
}

export function lastInputBlocksRestart(entry: AgentStatusEntry, inputAt: number): boolean {
  // Working-segment input and the open done tail may contain drafts; waiting/blocked or completed done-segment input was consumed. Check history too, and resolve boundary ties toward keeping the PTY alive.
  if (inputAt >= entry.stateStartedAt) {
    if (entry.state === 'working' || entry.state === 'done') {
      return true
    }
    if (inputAt > entry.stateStartedAt) {
      return false
    }
  }
  for (let i = entry.stateHistory.length - 1; i >= 0; i--) {
    const past = entry.stateHistory[i]
    if (!past || inputAt < past.startedAt) {
      continue
    }
    if (past.state === 'working') {
      return true
    }
    if (inputAt > past.startedAt) {
      return false
    }
  }
  return false
}
