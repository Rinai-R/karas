import { useEffect } from 'react'
import type React from 'react'
import type { WorkspaceStatus } from '../../../../../../shared/worktree/types'
import {
  hasWorkspaceDragData,
  readWorkspaceDragDataIds
} from '../../workspace-status/presentation/workspace-status-drag-data'

const WORKSPACE_STATUS_DROP_TARGET = '[data-workspace-status-drop-target]'
const WORKSPACE_PIN_DROP_TARGET = '[data-workspace-pin-drop-target]'

export function useWorkspaceStatusDocumentDrop({
  containerRef,
  enabled,
  onDragFinish,
  onMoveWorktreesToStatus,
  onPinWorktrees
}: {
  containerRef: React.RefObject<HTMLElement | null>
  enabled: boolean
  onDragFinish: () => void
  onMoveWorktreesToStatus: (worktreeIds: readonly string[], status: WorkspaceStatus) => void
  onPinWorktrees: (worktreeIds: readonly string[]) => void
}): void {
  useEffect(() => {
    if (!enabled) {
      return
    }

    const handleDrop = (event: DragEvent): void => {
      const dataTransfer = event.dataTransfer
      if (!dataTransfer || !hasWorkspaceDragData(dataTransfer)) {
        return
      }

      onDragFinish()

      const container = containerRef.current
      const target = event.target
      if (!container || !(target instanceof Element) || !container.contains(target)) {
        return
      }

      const pinTarget = target.closest<HTMLElement>(WORKSPACE_PIN_DROP_TARGET)
      const statusTarget = target.closest<HTMLElement>(WORKSPACE_STATUS_DROP_TARGET)
      const dropTarget =
        pinTarget && container.contains(pinTarget)
          ? pinTarget
          : statusTarget && container.contains(statusTarget)
            ? statusTarget
            : null
      if (!dropTarget) {
        return
      }

      const worktreeIds = readWorkspaceDragDataIds(dataTransfer)
      if (worktreeIds.length === 0) {
        return
      }

      // Preload intercepts native drops before React; commit status drops from this capture listener.
      event.preventDefault()
      event.stopPropagation()
      if (dropTarget === pinTarget) {
        onPinWorktrees(worktreeIds)
      } else if (dropTarget.dataset.workspaceStatus) {
        onMoveWorktreesToStatus(worktreeIds, dropTarget.dataset.workspaceStatus)
      }
    }

    document.addEventListener('drop', handleDrop, true)
    document.addEventListener('dragend', onDragFinish, true)
    return () => {
      document.removeEventListener('drop', handleDrop, true)
      document.removeEventListener('dragend', onDragFinish, true)
    }
  }, [containerRef, enabled, onDragFinish, onMoveWorktreesToStatus, onPinWorktrees])
}
