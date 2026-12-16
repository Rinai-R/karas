import { useSyncExternalStore } from 'react'
import { useAppStore } from '@/store'
import { findSiblingGroupId } from '../../../../../../shared/workspace-layout/tab-groups/tab-group-layout-tree'
import { requestNativeChatComposerFocus } from '../../composer/focus/native-chat-composer-focus-intent'
import {
  moveTabToGroup,
  moveTabToNewPaneColumn
} from '../../../tab-bar/pane-actions/tab-move-to-pane-column'

/** A live side chat forked beside its source chat, supporting minimize, restore, promote, and discard. */
export type NativeChatSideChatLink = {
  sourceTabId: string
  worktreeId: string
  sideTabId: string
  sessionId: string
  minimized: boolean
  working: boolean
}

const bySideTabId = new Map<string, NativeChatSideChatLink>()
const bySourceTabId = new Map<string, NativeChatSideChatLink>()
const listeners = new Set<() => void>()
let storeSubscribed = false

function emit(): void {
  for (const listener of listeners) {
    listener()
  }
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

function ensureStorePruning(): void {
  if (storeSubscribed) {
    return
  }
  storeSubscribed = true
  useAppStore.subscribe((state, previous) => {
    if (state.unifiedTabsByWorktree === previous.unifiedTabsByWorktree || bySideTabId.size === 0) {
      return
    }
    let changed = false
    for (const link of bySideTabId.values()) {
      const tabs = state.unifiedTabsByWorktree[link.worktreeId] ?? []
      const sideExists = tabs.some((tab) => tab.id === link.sideTabId)
      const sourceExists = tabs.some((tab) => tab.id === link.sourceTabId)
      if (!sideExists || !sourceExists) {
        bySideTabId.delete(link.sideTabId)
        if (bySourceTabId.get(link.sourceTabId)?.sideTabId === link.sideTabId) {
          bySourceTabId.delete(link.sourceTabId)
        }
        changed = true
      }
    }
    if (changed) {
      emit()
    }
  })
}

export function registerNativeChatSideChat(args: {
  sourceTabId: string
  worktreeId: string
  sideTabId: string
  sessionId: string
}): NativeChatSideChatLink {
  ensureStorePruning()
  const existingForSource = bySourceTabId.get(args.sourceTabId)
  if (existingForSource && existingForSource.sideTabId !== args.sideTabId) {
    bySideTabId.delete(existingForSource.sideTabId)
  }
  const link: NativeChatSideChatLink = {
    sourceTabId: args.sourceTabId,
    worktreeId: args.worktreeId,
    sideTabId: args.sideTabId,
    sessionId: args.sessionId,
    minimized: false,
    working: false
  }
  bySideTabId.set(link.sideTabId, link)
  bySourceTabId.set(link.sourceTabId, link)
  emit()
  return link
}

export function getNativeChatSideChatForSource(
  sourceTabId: string
): NativeChatSideChatLink | undefined {
  return bySourceTabId.get(sourceTabId)
}

export function getNativeChatSideChatEntry(sideTabId: string): NativeChatSideChatLink | undefined {
  return bySideTabId.get(sideTabId)
}

export function setNativeChatSideChatWorking(sideTabId: string, working: boolean): void {
  const current = bySideTabId.get(sideTabId)
  if (!current || current.working === working) {
    return
  }
  const next: NativeChatSideChatLink = { ...current, working }
  bySideTabId.set(sideTabId, next)
  if (bySourceTabId.get(next.sourceTabId)?.sideTabId === sideTabId) {
    bySourceTabId.set(next.sourceTabId, next)
  }
  emit()
}

export function promoteNativeChatSideChat(sideTabId: string): void {
  const current = bySideTabId.get(sideTabId)
  if (!current) {
    return
  }
  bySideTabId.delete(sideTabId)
  if (bySourceTabId.get(current.sourceTabId)?.sideTabId === sideTabId) {
    bySourceTabId.delete(current.sourceTabId)
  }
  emit()
}

function updateMinimized(sideTabId: string, minimized: boolean): NativeChatSideChatLink | null {
  const current = bySideTabId.get(sideTabId)
  if (!current) {
    return null
  }
  if (current.minimized === minimized) {
    return current
  }
  const next: NativeChatSideChatLink = { ...current, minimized }
  bySideTabId.set(sideTabId, next)
  if (bySourceTabId.get(next.sourceTabId)?.sideTabId === sideTabId) {
    bySourceTabId.set(next.sourceTabId, next)
  }
  emit()
  return next
}

/** Moves the side chat into the source pane's background so the right split collapses while the
 *  session stays alive and streaming, then refocuses the main chat composer. */
export function minimizeNativeChatSideChat(sideTabId: string): boolean {
  const link = bySideTabId.get(sideTabId)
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
  updateMinimized(sideTabId, true)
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
  const link = bySourceTabId.get(sourceTabId)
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
  updateMinimized(link.sideTabId, false)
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
  const link = bySideTabId.get(sideTabId)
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

export function useNativeChatSideChatForSource(
  sourceTabId: string
): NativeChatSideChatLink | undefined {
  return useSyncExternalStore(
    subscribe,
    () => bySourceTabId.get(sourceTabId),
    () => undefined
  )
}

export function useNativeChatSideChatEntry(sideTabId: string): NativeChatSideChatLink | undefined {
  return useSyncExternalStore(
    subscribe,
    () => bySideTabId.get(sideTabId),
    () => undefined
  )
}

export function useIsMinimizedSideChatTab(tabId: string): boolean {
  return useSyncExternalStore(
    subscribe,
    () => bySideTabId.get(tabId)?.minimized === true,
    () => false
  )
}

/** Test-only cleanup helper. */
export function resetNativeChatSideChatRegistryForTests(): void {
  bySideTabId.clear()
  bySourceTabId.clear()
  emit()
}
