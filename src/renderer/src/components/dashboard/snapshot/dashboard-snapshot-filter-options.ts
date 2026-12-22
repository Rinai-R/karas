import type { AppState } from '@/store/types'
import type { DashboardFilterOptions } from '../../../../../shared/agent-status/presentation/dashboard-snapshot'
import { DEFAULT_WORKSPACE_STATUSES } from '../../../../../shared/workspace/status/workspace-status-defaults'
import { boundedLabel } from './dashboard-card-labels'
import type { ActiveDashboardWorkspace } from './dashboard-snapshot-workspaces'
import { translateWorkspaceStatusLabel } from '@/components/sidebar/workspace-status/presentation/workspace-status-label'

export function buildDashboardSnapshotFilterOptions(
  state: Partial<Pick<AppState, 'workspaceStatuses'>>,
  activeWorkspaces: ActiveDashboardWorkspace[]
): DashboardFilterOptions {
  const projects = [
    ...new Map(activeWorkspaces.map((workspace) => [workspace.projectId, workspace])).values()
  ].map((workspace) => ({
    id: workspace.projectId,
    label: boundedLabel(workspace.projectName)
  }))
  const workspaceStatuses = (
    state.workspaceStatuses && state.workspaceStatuses.length > 0
      ? state.workspaceStatuses
      : DEFAULT_WORKSPACE_STATUSES
  ).map((status) => ({
    id: status.id,
    label: translateWorkspaceStatusLabel(status),
    color: status.color
  }))
  return { projects, workspaceStatuses }
}
