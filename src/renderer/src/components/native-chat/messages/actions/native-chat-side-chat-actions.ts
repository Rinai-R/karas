import { requestNativeChatComposerFocus } from '../../composer/focus/native-chat-composer-focus-intent'
import { findSiblingGroupId } from '../../../../../../shared/workspace-layout/tab-groups/tab-group-layout-tree'
import {
  moveTabToGroup,
  moveTabToNewPaneColumn
} from '../../../tab-bar/pane-actions/tab-move-to-pane-column'
import { useAppStore } from '@/store'
import { subscribeAppStoreKeys } from '@/store/use-app-store-keys'
import type { Tab } from '../../../../../../shared/workspace-layout/tab-groups/tab-types'
import {
  getNativeChatSideChatEntry,
  getNativeChatSideChatForSource,
  promoteNativeChatSideChat,
  setNativeChatSideChatMinimized
} from './native-chat-side-chat-registry'

const MOVE_SYNC_TIMEOUT_MS = 2000
const SEAM_SIDE_CHAT_FIELDS = ['unifiedTabsByWorktree'] as const

function focusTab(worktreeId: string, tabId: string): void {
  useAppStore.getState().activateTab(tabId, { worktreeId })
  requestNativeChatComposerFocus(tabId)
}

function findTabInWorktree(
  byWorktree: Record<string, Tab[]>,
  worktreeId: string,
  tabId: string
): Tab | undefined {
  return byWorktree[worktreeId]?.find((tab) => tab.id === tabId)
}

function waitForTabGroupChange(
  worktreeId: string,
  tabId: string,
  targetGroupId: string | null,
  onSettled: () => void
): void {
  const isSettled = (): boolean => {
    const tab = findTabInWorktree(useAppStore.getState().unifiedTabsByWorktree, worktreeId, tabId)
    if (!tab) {
      return true
    }
    return targetGroupId === null ? true : tab.groupId === targetGroupId
  }
  if (isSettled()) {
    onSettled()
    return
  }
  let done = false
  const finish = (): void => {
    if (done) {
      return
    }
    done = true
    clearTimeout(timer)
    unsub()
    onSettled()
  }
  const unsub = subscribeAppStoreKeys(SEAM_SIDE_CHAT_FIELDS, () => {
    if (isSettled()) {
      finish()
    }
  })
  const timer = setTimeout(finish, MOVE_SYNC_TIMEOUT_MS)
}

function moveTabBesideSource(worktreeId: string, sourceTabId: string, sideTabId: string): void {
  const state = useAppStore.getState()
  const sourceTab = findTabInWorktree(state.unifiedTabsByWorktree, worktreeId, sourceTabId)
  const sideTab = findTabInWorktree(state.unifiedTabsByWorktree, worktreeId, sideTabId)
  if (!sourceTab || !sideTab) {
    return
  }
  const finish = (): void => {
    focusTab(worktreeId, sideTabId)
  }
  if (sideTab.groupId !== sourceTab.groupId) {
    finish()
    return
  }
  const layout = state.layoutByWorktree[worktreeId]
  const siblingGroupId = layout ? findSiblingGroupId(layout, sourceTab.groupId) : null
  if (siblingGroupId) {
    const outcome = moveTabToGroup(
      { worktreeId, unifiedTabId: sideTabId, groupId: siblingGroupId },
      undefined,
      {
        refused: finish,
        moveHere: (move) => {
          move()
          finish()
        }
      }
    )
    if (outcome === 'owner') {
      waitForTabGroupChange(worktreeId, sideTabId, siblingGroupId, finish)
    } else {
      finish()
    }
    return
  }
  const outcome = moveTabToNewPaneColumn({
    worktreeId,
    unifiedTabId: sideTabId,
    groupId: sourceTab.groupId,
    direction: 'right',
    completion: {
      refused: finish,
      moveHere: (move) => {
        move()
        finish()
      }
    }
  })
  if (outcome !== 'owner') {
    finish()
    return
  }
  if (outcome === 'owner') {
    let done = false
    const settle = (): void => {
      if (done) {
        return
      }
      done = true
      clearTimeout(timer)
      unsub()
      finish()
    }
    const unsub = subscribeAppStoreKeys(SEAM_SIDE_CHAT_FIELDS, () => {
      const updated = findTabInWorktree(
        useAppStore.getState().unifiedTabsByWorktree,
        worktreeId,
        sideTabId
      )
      if (!updated || updated.groupId !== sourceTab.groupId) {
        settle()
      }
    })
    const timer = setTimeout(settle, MOVE_SYNC_TIMEOUT_MS)
  }
}

export function minimizeNativeChatSideChat(sideTabId: string): boolean {
  const link = getNativeChatSideChatEntry(sideTabId)
  if (!link) {
    return false
  }
  const state = useAppStore.getState()
  const sideTab = findTabInWorktree(state.unifiedTabsByWorktree, link.worktreeId, sideTabId)
  const sourceTab = findTabInWorktree(
    state.unifiedTabsByWorktree,
    link.worktreeId,
    link.sourceTabId
  )
  if (!sideTab || !sourceTab) {
    return false
  }
  setNativeChatSideChatMinimized(sideTabId, true)
  const refocusSource = (): void => {
    focusTab(link.worktreeId, link.sourceTabId)
  }
  if (sideTab.groupId === sourceTab.groupId) {
    refocusSource()
    return true
  }
  const outcome = moveTabToGroup(
    { worktreeId: link.worktreeId, unifiedTabId: sideTabId, groupId: sourceTab.groupId },
    undefined,
    {
      refused: refocusSource,
      moveHere: (move) => {
        move()
        refocusSource()
      }
    }
  )
  if (outcome === 'owner') {
    waitForTabGroupChange(link.worktreeId, sideTabId, sourceTab.groupId, refocusSource)
  } else {
    refocusSource()
  }
  return true
}

export function restoreNativeChatSideChat(sourceTabId: string): boolean {
  const link = getNativeChatSideChatForSource(sourceTabId)
  if (!link) {
    return false
  }
  if (link.minimized) {
    setNativeChatSideChatMinimized(link.sideTabId, false)
  }
  moveTabBesideSource(link.worktreeId, link.sourceTabId, link.sideTabId)
  return true
}

export function closeNativeChatSideChat(
  sideTabId: string,
  closeTab: (tabId: string) => void
): void {
  const link = getNativeChatSideChatEntry(sideTabId)
  promoteNativeChatSideChat(sideTabId)
  closeTab(sideTabId)
  if (link) {
    focusTab(link.worktreeId, link.sourceTabId)
  }
}
