import { useLayoutEffect } from 'react'
import { usePaneTitleOverlayGeometry } from '../titles/use-pane-title-overlay-geometry'
import { fitPanes } from '../viewport/mounted-pane-fit'
import { useTerminalShutdownBufferCapture } from '../snapshots/use-terminal-shutdown-buffer-capture'
import { usePaneTitleRenameBlurIntent } from '../titles/use-pane-title-rename-blur-intent'
import type { TerminalPaneMountedController } from '../mounting/use-terminal-pane-lifecycle-stage'

export function useTerminalPaneTitleEffects(controller: TerminalPaneMountedController): void {
  const {
    clearedScrollbackLeafIdsRef,
    containerRef,
    expandedPaneId,
    isolatedPaneKey,
    isVisible,
    managerRef,
    terminalManager,
    paneCount,
    paneLayoutRevision,
    paneTitles,
    paneTransportsRef,
    renamingPaneId,
    renameInputRef,
    renameUserRequestedBlurCommitRef,
    setPaneTitleOverlayRects,
    setTabLayout,
    setTabLocalOnlyScrollback,
    shouldMeasureHiddenStartup,
    tabId,
    worktreeId
  } = controller

  useLayoutEffect(() => {
    const manager = managerRef.current
    if (!terminalManager || manager !== terminalManager) {
      return
    }
    let needsFit = false
    for (const pane of manager.getPanes()) {
      const hasTitle = Boolean(paneTitles[pane.id]) || renamingPaneId === pane.id
      if (pane.container.hasAttribute('data-has-title') !== hasTitle) {
        pane.container.toggleAttribute('data-has-title', hasTitle)
        needsFit = true
      }
    }
    if (needsFit && (isVisible || shouldMeasureHiddenStartup)) {
      fitPanes(manager)
    }
  }, [
    paneCount,
    paneLayoutRevision,
    paneTitles,
    renamingPaneId,
    isVisible,
    shouldMeasureHiddenStartup,
    managerRef,
    terminalManager
  ])

  usePaneTitleOverlayGeometry({
    terminalManager,
    containerRef,
    expandedPaneId,
    isolatedPaneKey,
    isVisible,
    managerRef,
    paneCount,
    paneLayoutRevision,
    paneTitles,
    renamingPaneId,
    setPaneTitleOverlayRects,
    shouldMeasureHiddenStartup
  })

  useTerminalShutdownBufferCapture({
    clearedScrollbackLeafIdsRef,
    managerRef,
    paneTransportsRef,
    setTabLayout,
    setTabLocalOnlyScrollback,
    tabId,
    worktreeId
  })

  usePaneTitleRenameBlurIntent({ renamingPaneId, renameInputRef, renameUserRequestedBlurCommitRef })
}
