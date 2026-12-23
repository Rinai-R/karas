import type { IpcHandleRegistrar } from '../../lazy-ipc-handle-group'
import type { WorkspaceSleepRequest } from '../../../../shared/workspace/lifecycle/workspace-sleep'
import type { WorktreeIpcContext } from '../worktree-ipc-context'

export function registerWorktreeSleepHandlers(
  context: WorktreeIpcContext,
  ipc: IpcHandleRegistrar
): void {
  ipc.handle('worktrees:sleep', (_event, request: WorkspaceSleepRequest) =>
    context.runtime.sleepWorkspaces({
      targets: request.targets,
      markChatsAsleep: request.markChatsAsleep
    })
  )
  // Reopening during sleep must preserve the running VM.
  ipc.handle('worktrees:sleepReopened', (_event, worktreeId: string) =>
    context.runtime.noteWorkspaceReopened(worktreeId)
  )
}
