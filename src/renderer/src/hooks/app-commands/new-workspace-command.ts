import {
  buildProjectWindowComposerModalData,
  buildWorkspaceWindowComposerModalData
} from '@/lib/workspace/creation/project-window-create-target'
import type { WorkspaceCreationTargetHint } from '@/lib/workspace/creation/project-host-workspace-target'
import { selectFolderWorkspaces } from '@/store/workspaces/catalog/workspace-record-fields'
import type { AppState } from '../../store/types'

type NewWorkspaceShortcutModalData = {
  telemetrySource: 'shortcut'
  initialRepoId?: string
  initialProjectGroupId?: string
  initialWorkspaceTarget?: WorkspaceCreationTargetHint
  lockProject?: boolean
}

export function buildNewWorkspaceShortcutModalData(
  state: Partial<
    Pick<
      AppState,
      | 'repos'
      | 'projectHostSetups'
      | 'folderWorkspaces'
      | 'activeWorkspaceKey'
      | 'activeWorktreeId'
      | 'activeWorkspaceExecutionHostId'
      | 'activeRepoId'
    >
  >
): NewWorkspaceShortcutModalData {
  const scopedWindowSeed =
    buildProjectWindowComposerModalData(
      {
        repos: state.repos ?? [],
        projectHostSetups: state.projectHostSetups ?? []
      },
      'shortcut'
    ) ??
    buildWorkspaceWindowComposerModalData(
      {
        repos: state.repos ?? [],
        projectHostSetups: state.projectHostSetups ?? [],
        folderWorkspaces: selectFolderWorkspaces(state),
        activeWorkspaceKey: state.activeWorkspaceKey,
        activeWorktreeId: state.activeWorktreeId,
        activeWorkspaceExecutionHostId: state.activeWorkspaceExecutionHostId,
        activeRepoId: state.activeRepoId
      },
      'shortcut'
    )
  return scopedWindowSeed
    ? { ...scopedWindowSeed, telemetrySource: 'shortcut' }
    : { telemetrySource: 'shortcut' }
}

export function openNewWorkspaceFromShortcut(
  state: Pick<AppState, 'activeModal' | 'openModal'> &
    Partial<
      Pick<
        AppState,
        | 'repos'
        | 'projectHostSetups'
        | 'folderWorkspaces'
        | 'activeWorkspaceKey'
        | 'activeWorktreeId'
        | 'activeWorkspaceExecutionHostId'
        | 'activeRepoId'
      >
    >
): void {
  if (state.activeModal === 'new-workspace-composer') {
    return
  }
  state.openModal('new-workspace-composer', buildNewWorkspaceShortcutModalData(state))
}
