import { useCallback, useMemo } from 'react'
import { useAppStoreFields, useAppStoreKey } from '@/store/use-app-store-keys'
import { useShallow } from '@/store/shallow'
import {
  selectSidebarWorkspaceStatuses,
  selectWorkspaceStatusesForHost,
  type StatusColumnOwner
} from '@/store/workspaces/status/host-workspace-status-columns'
import type { WorkspaceStatusDefinition, Worktree } from '../../../../../../shared/worktree/types'

/** The columns cards group by: local ones plus the paired hosts' columns their own cards use. Edits use the local list. */
export function useSidebarWorkspaceStatuses(): readonly WorkspaceStatusDefinition[] {
  return useAppStoreFields(
    [
      'workspaceStatuses',
      'hostWorkspaceStatuses',
      'removedRuntimeEnvironmentIds',
      'worktreesByRepo',
      'folderWorkspaces'
    ],
    useShallow(selectSidebarWorkspaceStatuses)
  )
}

/**
 * A context menu's columns: a paired host's own only when every card is on that host. Each card
 * still resolves against its own host's columns, so a mixed selection compares like with like.
 */
export function useContextWorkspaceStatuses(worktrees: readonly Worktree[]): {
  workspaceStatuses: readonly WorkspaceStatusDefinition[]
  statusesForWorktree: (worktree: Worktree) => readonly WorkspaceStatusDefinition[]
} {
  const workspaceStatuses = useAppStoreKey('workspaceStatuses')
  const hostWorkspaceStatuses = useAppStoreKey('hostWorkspaceStatuses')
  const removedRuntimeEnvironmentIds = useAppStoreKey('removedRuntimeEnvironmentIds')
  const owners = new Set(
    worktrees.map((item) => item.runtimeOwnerEnvironmentId ?? item.hostId ?? 'local')
  )
  const sharedOwner = owners.size === 1 ? (worktrees[0] ?? null) : null
  const statusesForWorktree = useCallback(
    (owner: StatusColumnOwner | null) =>
      selectWorkspaceStatusesForHost(
        { workspaceStatuses, hostWorkspaceStatuses, removedRuntimeEnvironmentIds },
        owner
      ),
    [workspaceStatuses, hostWorkspaceStatuses, removedRuntimeEnvironmentIds]
  )
  const offered = useMemo(
    () => statusesForWorktree(sharedOwner),
    [statusesForWorktree, sharedOwner]
  )
  return { workspaceStatuses: offered, statusesForWorktree }
}
