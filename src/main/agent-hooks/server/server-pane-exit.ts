import type { AgentProcessPresence } from '../../../shared/agent-status/process/agent-process-presence'
import { recordAgentExit } from './agent-exit-evidence'
import { AgentHookServerState } from './server-state'
export abstract class AgentHookServerPaneExit extends AgentHookServerState {
  protected recordPaneAgentExit(paneKey: string, presence: AgentProcessPresence): void {
    recordAgentExit(this.agentExitedAtByPaneKey, this.paneKeysWithAliases(paneKey), presence)
    this.scheduleStatusPersist()
  }
  protected paneKeysWithAliases(paneKey: string): Set<string> {
    const stable = this.resolvePaneKeyAlias(paneKey)
    const aliases = [...this.legacyPaneKeyAliases].filter(([, a]) => a.stablePaneKey === stable)
    return new Set([stable, paneKey, ...aliases.map(([aliasKey]) => aliasKey)])
  }
}
