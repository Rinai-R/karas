import type { TerminalTab } from '../../../../../shared/workspace-layout/terminal-tab-types'
import type { WorkspaceSessionState } from '../../../../../shared/workspace-session/workspace-session-state-types'
import { hydrateWorkspaceTerminalRows } from './terminal-session-row-hydration'

export type WorkspaceTerminalRowPlan = {
  canonicalTabIdBySubsumedTabId: Map<string, string>
  reconnectPtyIdByRetainedTabId: Map<string, string>
  releasedPtyIdsByTabId: Map<string, Set<string>>
  tabsByWorktree: Record<string, TerminalTab[]>
  validTabIds: Set<string>
}

export function buildWorkspaceTerminalRowPlan(
  session: WorkspaceSessionState,
  validWorktreeIds: ReadonlySet<string>,
  /** Rows whose saved title is live, so restore's agent-title reset skips them. */
  liveTitleTabIds?: Pick<ReadonlySet<string>, 'has'>
): WorkspaceTerminalRowPlan {
  const rowHydrationByWorktree = Object.entries(session.tabsByWorktree)
    .filter(([worktreeId]) => validWorktreeIds.has(worktreeId))
    .map(
      ([worktreeId, tabs]) =>
        [
          worktreeId,
          hydrateWorkspaceTerminalRows(session, worktreeId, tabs, liveTitleTabIds)
        ] as const
    )
  const tabsByWorktree: Record<string, TerminalTab[]> = Object.fromEntries(
    rowHydrationByWorktree
      .map(([worktreeId, hydration]) => [worktreeId, hydration.rows] as const)
      .filter(
        ([worktreeId, tabs]) => tabs.length > 0 || session.tabsByWorktree[worktreeId]?.length === 0
      )
  )
  const releasedPtyIdsByTabId = new Map<string, Set<string>>(
    rowHydrationByWorktree.flatMap(([, hydration]) => [...hydration.releasedPtyIdsByTabId])
  )
  const reconnectPtyIdByRetainedTabId = new Map<string, string>(
    rowHydrationByWorktree.flatMap(([, hydration]) => [...hydration.reconnectPtyIdByRetainedTabId])
  )
  const canonicalTabIdBySubsumedTabId = new Map<string, string>(
    rowHydrationByWorktree.flatMap(([, hydration]) => [...hydration.canonicalTabIdBySubsumedTabId])
  )
  const validTabIds = new Set(
    Object.values(tabsByWorktree)
      .flat()
      .map((tab) => tab.id)
  )
  return {
    canonicalTabIdBySubsumedTabId,
    reconnectPtyIdByRetainedTabId,
    releasedPtyIdsByTabId,
    tabsByWorktree,
    validTabIds
  }
}
