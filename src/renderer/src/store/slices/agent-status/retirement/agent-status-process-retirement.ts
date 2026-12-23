import type { AppState } from '../../../types'
import { pruneMigrationUnsupportedEntries } from './agent-status-migration-unsupported-entries'
import { removePaneKeys } from '../pane-authority/agent-status-pane-keyed-records'

export function agentProcessRetirementPatch(state: AppState, paneKey: string) {
  const agentLaunchConfigByPaneKey = removePaneKeys(
    state.agentLaunchConfigByPaneKey,
    new Set([paneKey])
  )
  const migration = pruneMigrationUnsupportedEntries(
    state.migrationUnsupportedByPtyId,
    (entry) => entry.paneKey === paneKey
  )
  return {
    changed: agentLaunchConfigByPaneKey !== state.agentLaunchConfigByPaneKey || migration.changed,
    patch: {
      agentLaunchConfigByPaneKey,
      migrationUnsupportedByPtyId: migration.next
    }
  }
}
