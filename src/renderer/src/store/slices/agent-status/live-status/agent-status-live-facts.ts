import type { AppState } from '../../../types'
import type { AgentStatusEntry } from '../../../../../../shared/agent-status/contracts/agent-status-types'
import { isSmartSortRelevantAgentChange } from '../../../../../../shared/sidebar-list/sorting/smart-sort-agent-change'
import {
  findAgentPaneWorktreeId,
  isAgentCompletionState
} from '../pane-authority/agent-status-pane-key-tab-binding'
import { pruneMigrationUnsupportedEntries } from '../retirement/agent-status-migration-unsupported-entries'
import { agentMainAgentVerdict } from '../../../../../../shared/agent-status/lifecycle/agent-main-agent-verdict'

export type AgentStatusLiveFacts = {
  migrationUnsupported: ReturnType<typeof pruneMigrationUnsupportedEntries>
  completionRefreshWorktreeId: string | null
  sortRelevantChange: boolean
  aggregateRelevantChange: boolean
}

export type AgentStatusLiveFactsArgs = {
  state: AppState
  paneKey: string
  entry: AgentStatusEntry
  existing: AgentStatusEntry | undefined
  commandCodeNewTurn: boolean
  updatedAt: number
}

export function deriveAgentStatusLiveFacts(args: AgentStatusLiveFactsArgs): AgentStatusLiveFacts {
  const { state, paneKey, entry, existing, commandCodeNewTurn, updatedAt } = args
  const completionRefreshWorktreeId =
    isAgentCompletionState(entry.state) &&
    entry.sessionBoundary !== true &&
    existing !== undefined &&
    !isAgentCompletionState(existing.state)
      ? (entry.worktreeId ?? findAgentPaneWorktreeId(state, paneKey))
      : null
  const attributionChanged =
    existing?.worktreeId !== entry.worktreeId || existing?.tabId !== entry.tabId
  const sortRelevantChange =
    isSmartSortRelevantAgentChange(existing, entry, updatedAt) ||
    commandCodeNewTurn ||
    existing?.firstStateStartedAt !== entry.firstStateStartedAt
  const doneRowFieldsChanged =
    existing?.state === 'done' &&
    entry.state === 'done' &&
    (entry.prompt !== existing.prompt ||
      entry.updatedAt !== existing.updatedAt ||
      entry.stateStartedAt !== existing.stateStartedAt ||
      entry.agentType !== existing.agentType ||
      entry.model !== existing.model ||
      entry.modelSwitchCommand !== existing.modelSwitchCommand ||
      entry.terminalTitle !== existing.terminalTitle ||
      entry.toolName !== existing.toolName ||
      entry.toolInput !== existing.toolInput ||
      entry.lastAssistantMessage !== existing.lastAssistantMessage ||
      entry.lastAssistantMessageIsToolOutput !== existing.lastAssistantMessageIsToolOutput ||
      entry.orchestration !== existing.orchestration ||
      entry.subagents !== existing.subagents ||
      entry.children !== existing.children ||
      entry.providerSession !== existing.providerSession)
  // Verdicts move no clocks: failures preserve done completion and working subagent state/start.
  const verdictChanged =
    !!existing && agentMainAgentVerdict(entry) !== agentMainAgentVerdict(existing)
  const aggregateRelevantChange =
    sortRelevantChange ||
    attributionChanged ||
    existing?.workingMode !== entry.workingMode ||
    verdictChanged ||
    doneRowFieldsChanged
  const migrationUnsupported = pruneMigrationUnsupportedEntries(
    state.migrationUnsupportedByPtyId,
    (migrationEntry) => migrationEntry.paneKey === paneKey
  )
  return {
    migrationUnsupported,
    completionRefreshWorktreeId,
    sortRelevantChange,
    aggregateRelevantChange
  }
}
