import { useAppStore } from '@/store'
import { findSiblingGroupId } from '../../../../../../shared/workspace-layout/tab-groups/tab-group-layout-tree'
import { requestNativeChatComposerFocus } from '../../composer/focus/native-chat-composer-focus-intent'
import {
  moveTabToGroup,
  moveTabToNewPaneColumn
} from '../../../tab-bar/pane-actions/tab-move-to-pane-column'
import {
  getNativeChatSideChatEntry,
  getNativeChatSideChatForSource,
  promoteNativeChatSideChat,
  writeTabSideChat
} from './native-chat-side-chat-registry'

/** Moves the side chat into the source pane's background so the right split collapses while the
 *  session stays alive and streaming, then refocuses the main chat composer. */
export function minimizeNativeChatSideChat(sideTabId: string): boolean {
  const link = getNativeChatSideChatEntry(sideTabId)
  if (!link) {
    return false
  }
  const state = useAppStore.getState()
  const tabs = state.unifiedTabsByWorktree[link.worktreeId] ?? []
  const sideTab = tabs.find((tab) => tab.id === link.sideTabId)
  const sourceTab = tabs.find((tab) => tab.id === link.sourceTabId)
  if (!sideTab || !sourceTab) {
    promoteNativeChatSideChat(sideTabId)
    return false
  }
  writeTabSideChat(link.worktreeId, sideTabId, {
    sourceTabId: link.sourceTabId,
    minimized: true
  })
  const refocusSource = (): void => {
    const latest = useAppStore.getState()
    if (!latest.unifiedTabsByWorktree[link.worktreeId]?.some((t) => t.id === link.sourceTabId)) {
      return
    }
    latest.activateTab(link.sourceTabId, { worktreeId: link.worktreeId })
    requestNativeChatComposerFocus(link.sourceTabId)
  }
  if (sideTab.groupId !== sourceTab.groupId) {
    const result = moveTabToGroup(
      { worktreeId: link.worktreeId, unifiedTabId: link.sideTabId, groupId: sourceTab.groupId },
      undefined,
      {
        refused: refocusSource,
        moveHere: (move) => {
          move()
          refocusSource()
        }
      }
    )
    if (result === 'owner') {
      const unsub = useAppStore.subscribe((next) => {
        const moved = next.unifiedTabsByWorktree[link.worktreeId]?.find(
          (t) => t.id === link.sideTabId
        )
        if (!moved || moved.groupId === sourceTab.groupId) {
          unsub()
          clearTimeout(timer)
          refocusSource()
        }
      })
      const timer = setTimeout(() => {
        unsub()
        refocusSource()
      }, 2000)
      return true
    }
  }
  refocusSource()
  return true
}

/** Brings an existing (or minimized) side chat back beside its source chat and focuses its composer. */
export function restoreNativeChatSideChat(sourceTabId: string): boolean {
  const link = getNativeChatSideChatForSource(sourceTabId)
  if (!link) {
    return false
  }
  const state = useAppStore.getState()
  const tabs = state.unifiedTabsByWorktree[link.worktreeId] ?? []
  const sideTab = tabs.find((tab) => tab.id === link.sideTabId)
  const sourceTab = tabs.find((tab) => tab.id === link.sourceTabId)
  if (!sideTab || !sourceTab) {
    promoteNativeChatSideChat(link.sideTabId)
    return false
  }
  writeTabSideChat(link.worktreeId, link.sideTabId, {
    sourceTabId: link.sourceTabId,
    minimized: false
  })
  const focusSide = (): void => {
    const latest = useAppStore.getState()
    if (!latest.unifiedTabsByWorktree[link.worktreeId]?.some((t) => t.id === link.sideTabId)) {
      return
    }
    latest.activateTab(link.sideTabId, { worktreeId: link.worktreeId })
    requestNativeChatComposerFocus(link.sideTabId)
  }
  if (sideTab.groupId === sourceTab.groupId) {
    const layout = state.layoutByWorktree[link.worktreeId]
    const sibling = layout ? findSiblingGroupId(layout, sourceTab.groupId) : null
    const completion = {
      refused: focusSide,
      moveHere: (move: () => void) => {
        move()
        focusSide()
      }
    }
    const result = sibling
      ? moveTabToGroup(
          { worktreeId: link.worktreeId, unifiedTabId: link.sideTabId, groupId: sibling },
          undefined,
          completion
        )
      : moveTabToNewPaneColumn({
          worktreeId: link.worktreeId,
          unifiedTabId: link.sideTabId,
          groupId: sourceTab.groupId,
          direction: 'right',
          completion
        })
    if (result === 'owner') {
      const unsub = useAppStore.subscribe((next) => {
        const moved = next.unifiedTabsByWorktree[link.worktreeId]?.find(
          (t) => t.id === link.sideTabId
        )
        if (!moved || moved.groupId !== sourceTab.groupId) {
          unsub()
          clearTimeout(timer)
          focusSide()
        }
      })
      const timer = setTimeout(() => {
        unsub()
        focusSide()
      }, 2000)
      return true
    }
  }
  focusSide()
  return true
}

/** Closes the ephemeral side chat tab and returns focus to the main chat composer. */
export function closeNativeChatSideChat(
  sideTabId: string,
  closeTab: (tabId: string) => void
): void {
  const link = getNativeChatSideChatEntry(sideTabId)
  promoteNativeChatSideChat(sideTabId)
  closeTab(sideTabId)
  if (!link) {
    return
  }
  const latest = useAppStore.getState()
  if (latest.unifiedTabsByWorktree[link.worktreeId]?.some((t) => t.id === link.sourceTabId)) {
    latest.activateTab(link.sourceTabId, { worktreeId: link.worktreeId })
    requestNativeChatComposerFocus(link.sourceTabId)
  }
}
