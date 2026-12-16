import { useSyncExternalStore } from 'react'
import { useAppStore } from '@/store'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import type { Tab } from '../../../../../../shared/workspace-layout/tab-groups/tab-types'

export {
  closeNativeChatSideChat,
  minimizeNativeChatSideChat,
  restoreNativeChatSideChat
} from './native-chat-side-chat-actions'

/** A live side chat forked beside its source chat, backed by Tab.sideChat metadata in the workspace store. */
export type NativeChatSideChatLink = {
  sourceTabId: string
  worktreeId: string
  sideTabId: string
  sessionId: string
  minimized: boolean
  working: boolean
}

const workingSideTabIds = new Set<string>()
const workingListeners = new Set<() => void>()

function emitWorking(): void {
  for (const listener of workingListeners) {
    listener()
  }
}

function subscribeWorking(listener: () => void): () => void {
  workingListeners.add(listener)
  return () => {
    workingListeners.delete(listener)
  }
}

function findTabEntry(tabId: string): { worktreeId: string; tab: Tab } | undefined {
  const byWorktree = useAppStore.getState().unifiedTabsByWorktree
  for (const [worktreeId, tabs] of Object.entries(byWorktree)) {
    const tab = tabs.find((candidate) => candidate.id === tabId)
    if (tab) {
      return { worktreeId, tab }
    }
  }
  return undefined
}

function toLink(worktreeId: string, tab: Tab): NativeChatSideChatLink | undefined {
  if (!tab.sideChat) {
    return undefined
  }
  const tabs = useAppStore.getState().unifiedTabsByWorktree[worktreeId] ?? []
  if (!tabs.some((candidate) => candidate.id === tab.sideChat?.sourceTabId)) {
    return undefined
  }
  return {
    sourceTabId: tab.sideChat.sourceTabId,
    worktreeId,
    sideTabId: tab.id,
    sessionId: tab.entityId,
    minimized: tab.sideChat.minimized === true,
    working: workingSideTabIds.has(tab.id)
  }
}

export function writeTabSideChat(
  worktreeId: string,
  sideTabId: string,
  sideChat: Tab['sideChat']
): boolean {
  const state = useAppStore.getState()
  const tabs = state.unifiedTabsByWorktree[worktreeId]
  if (!tabs) {
    return false
  }
  let changed = false
  const nextTabs = tabs.map((tab) => {
    if (tab.id !== sideTabId) {
      if (sideChat && tab.sideChat?.sourceTabId === sideChat.sourceTabId) {
        changed = true
        const { sideChat: _removed, ...rest } = tab
        return rest
      }
      return tab
    }
    changed = true
    if (!sideChat) {
      const { sideChat: _removed, ...rest } = tab
      return rest
    }
    return { ...tab, sideChat }
  })
  if (!changed) {
    return false
  }
  useAppStore.setState({
    unifiedTabsByWorktree: {
      ...state.unifiedTabsByWorktree,
      [worktreeId]: nextTabs
    }
  })
  return true
}

export function registerNativeChatSideChat(args: {
  sourceTabId: string
  worktreeId: string
  sideTabId: string
  sessionId: string
}): NativeChatSideChatLink {
  writeTabSideChat(args.worktreeId, args.sideTabId, {
    sourceTabId: args.sourceTabId,
    minimized: false
  })
  return {
    sourceTabId: args.sourceTabId,
    worktreeId: args.worktreeId,
    sideTabId: args.sideTabId,
    sessionId: args.sessionId,
    minimized: false,
    working: workingSideTabIds.has(args.sideTabId)
  }
}

export function getNativeChatSideChatForSource(
  sourceTabId: string
): NativeChatSideChatLink | undefined {
  const byWorktree = useAppStore.getState().unifiedTabsByWorktree
  for (const [worktreeId, tabs] of Object.entries(byWorktree)) {
    const match = tabs.find((tab) => tab.sideChat?.sourceTabId === sourceTabId)
    if (match) {
      return toLink(worktreeId, match)
    }
  }
  return undefined
}

export function getNativeChatSideChatEntry(sideTabId: string): NativeChatSideChatLink | undefined {
  const found = findTabEntry(sideTabId)
  return found ? toLink(found.worktreeId, found.tab) : undefined
}

export function setNativeChatSideChatWorking(sideTabId: string, working: boolean): void {
  const had = workingSideTabIds.has(sideTabId)
  if (had === working) {
    return
  }
  if (working) {
    workingSideTabIds.add(sideTabId)
  } else {
    workingSideTabIds.delete(sideTabId)
  }
  emitWorking()
}

export function promoteNativeChatSideChat(sideTabId: string): void {
  const found = findTabEntry(sideTabId)
  if (found) {
    writeTabSideChat(found.worktreeId, sideTabId, undefined)
  }
  if (workingSideTabIds.delete(sideTabId)) {
    emitWorking()
  }
}

export function useNativeChatSideChatForSource(
  sourceTabId: string
): NativeChatSideChatLink | undefined {
  const tab = useAppStoreKey('unifiedTabsByWorktree', (byWorktree) => {
    for (const tabs of Object.values(byWorktree)) {
      const match = tabs.find((candidate) => candidate.sideChat?.sourceTabId === sourceTabId)
      if (match && tabs.some((candidate) => candidate.id === sourceTabId)) {
        return match
      }
    }
    return undefined
  })
  const working = useSyncExternalStore(
    subscribeWorking,
    () => (tab ? workingSideTabIds.has(tab.id) : false),
    () => false
  )
  if (!tab?.sideChat) {
    return undefined
  }
  return {
    sourceTabId,
    worktreeId: tab.worktreeId,
    sideTabId: tab.id,
    sessionId: tab.entityId,
    minimized: tab.sideChat.minimized === true,
    working
  }
}

export function useNativeChatSideChatEntry(sideTabId: string): NativeChatSideChatLink | undefined {
  const tab = useAppStoreKey('unifiedTabsByWorktree', (byWorktree) => {
    for (const tabs of Object.values(byWorktree)) {
      const match = tabs.find((candidate) => candidate.id === sideTabId)
      if (
        match?.sideChat &&
        tabs.some((candidate) => candidate.id === match.sideChat?.sourceTabId)
      ) {
        return match
      }
    }
    return undefined
  })
  const working = useSyncExternalStore(
    subscribeWorking,
    () => workingSideTabIds.has(sideTabId),
    () => false
  )
  if (!tab?.sideChat) {
    return undefined
  }
  return {
    sourceTabId: tab.sideChat.sourceTabId,
    worktreeId: tab.worktreeId,
    sideTabId,
    sessionId: tab.entityId,
    minimized: tab.sideChat.minimized === true,
    working
  }
}

export function useIsMinimizedSideChatTab(tabId: string): boolean {
  return useAppStoreKey('unifiedTabsByWorktree', (byWorktree) => {
    for (const tabs of Object.values(byWorktree)) {
      const tab = tabs.find((candidate) => candidate.id === tabId)
      if (tab) {
        return tab.sideChat?.minimized === true
      }
    }
    return false
  })
}

/** Test-only cleanup helper. */
export function resetNativeChatSideChatRegistryForTests(): void {
  workingSideTabIds.clear()
  emitWorking()
}
