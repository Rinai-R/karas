import type { AgentStatusIpcPayload } from '../../../shared/agent-status/contracts/agent-status-ipc-payload'
import { agentMainAgentVerdict } from '../../../shared/agent-status/lifecycle/agent-main-agent-verdict'

export type PaneAgentIdentity = {
  status: AgentStatusIpcPayload
  ended: boolean
  executionHost?: 'pane-owned' | 'shared' | 'unverifiable'
}

/** Read only a terminal hook row. Structured conversations have their own lifecycle. */
export function paneAgentIdentity(args: {
  paneKey: string
  row?: AgentStatusIpcPayload
  exitedAt?: number
  /** Process evidence that the pane's agent has ended. */
  ended?: boolean
}): PaneAgentIdentity | null {
  const { row } = args
  if (!row || row.structuredHost) {
    return null
  }
  // Resume-only rows carry placeholder status; read them as at rest without claiming a finished turn.
  const {
    workingMode: _workingMode,
    providerSessionOnly: _providerSessionOnly,
    ...placeholder
  } = row
  const status: AgentStatusIpcPayload = row.providerSessionOnly
    ? {
        ...placeholder,
        state: 'done',
        ...(agentMainAgentVerdict(row) === null ? { sessionBoundary: true } : {})
      }
    : row
  const observedAt = row.evidenceObservedAt ?? row.receivedAt
  return {
    status,
    ended: args.ended === true || (args.exitedAt !== undefined && args.exitedAt >= observedAt)
  }
}
