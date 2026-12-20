import { useSyncExternalStore } from 'react'
import { useAppStore } from '@/store'
import { subscribeAppStoreKeys, useAppStoreKey } from '@/store/use-app-store-keys'
import { recomputeOn } from '@/lib/recompute-on'
import type { Tab } from '../../../../../../shared/workspace-layout/tab-groups/tab-types'

export type NativeChatSideChatLink = {
  sourceTabId: string
  worktreeId: string
  sideTabId: string
  sessionId: string
  minimized: boolean
  working: boolean
}

type PersistedSideChatEntry = {
  sourceTabId: string
  worktreeId: string
  sideTabId: string
  sessionId: string
  minimized: boolean
}

const STORAGE_KEY = 'karas.native-chat.side-chat.links.v1'
const SEAM_SIDE_CHAT_TAB_FIELDS = ['unifiedTabsByWorktree', 'workspaceSessionReady'] as const

const entriesBySideTabId = new Map<string, PersistedSideChatEntry>()
const workingBySideTabId = new Set<string>()
const listeners = new Set<() => void>()
let version = 0

function loadFromStorage(): void {
  if (typeof window === 'undefined' || !window.sessionStorage) {
    return
  }
  try {
    const raw = window.sessionStorage.getItem(STORAGE_KEY)
    if (!raw) {
      return
    }
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) {
      return
    }
    for (const item of parsed) {
      if (
        item &&
        typeof item === 'object' &&
        typeof item.sourceTabId === 'string' &&
        typeof item.worktreeId === 'string' &&
        typeof item.sideTabId === 'string' &&
        typeof item.sessionId === 'string'
      ) {
        entriesBySideTabId.set(item.sideTabId, {
          sourceTabId: item.sourceTabId,
          worktreeId: item.worktreeId,
          sideTabId: item.sideTabId,
          sessionId: item.sessionId,
          minimized: item.minimized === true
        })
      }
    }
  } catch {
    // Ignore storage read errors in restricted environments.
  }
}

function saveToStorage(): void {
  if (typeof window === 'undefined' || !window.sessionStorage) {
    return
  }
  try {
    window.sessionStorage.setItem(STORAGE_KEY, JSON.stringify([...entriesBySideTabId.values()]))
  } catch {
    // Ignore storage quota errors.
  }
}

loadFromStorage()

function emit(): void {
  version += 1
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

function getVersion(): number {
  return version
}

function hasTab(byWorktree: Record<string, Tab[]>, worktreeId: string, tabId: string): boolean {
  return byWorktree[worktreeId]?.some((tab) => tab.id === tabId) === true
}

function toLink(entry: PersistedSideChatEntry): NativeChatSideChatLink {
  return {
    ...entry,
    working: workingBySideTabId.has(entry.sideTabId)
  }
}

function liveEntry(
  byWorktree: Record<string, Tab[]>,
  entry: PersistedSideChatEntry | undefined
): PersistedSideChatEntry | undefined {
  if (!entry) {
    return undefined
  }
  if (
    !hasTab(byWorktree, entry.worktreeId, entry.sideTabId) ||
    !hasTab(byWorktree, entry.worktreeId, entry.sourceTabId)
  ) {
    return undefined
  }
  return entry
}

function pruneDeadEntries(byWorktree: Record<string, Tab[]>, workspaceSessionReady: boolean): void {
  if (entriesBySideTabId.size === 0) {
    return
  }
  let removed = false
  for (const [sideTabId, entry] of entriesBySideTabId) {
    if (!(entry.worktreeId in byWorktree) && !workspaceSessionReady) {
      continue
    }
    if (!liveEntry(byWorktree, entry)) {
      entriesBySideTabId.delete(sideTabId)
      workingBySideTabId.delete(sideTabId)
      removed = true
    }
  }
  if (removed) {
    saveToStorage()
    emit()
  }
}

subscribeAppStoreKeys(SEAM_SIDE_CHAT_TAB_FIELDS, () => {
  const { unifiedTabsByWorktree, workspaceSessionReady } = useAppStore.getState()
  pruneDeadEntries(unifiedTabsByWorktree, workspaceSessionReady)
})

export function registerNativeChatSideChat(link: {
  sourceTabId: string
  worktreeId: string
  sideTabId: string
  sessionId: string
}): void {
  for (const existing of entriesBySideTabId.values()) {
    if (existing.sourceTabId === link.sourceTabId && existing.sideTabId !== link.sideTabId) {
      entriesBySideTabId.delete(existing.sideTabId)
      workingBySideTabId.delete(existing.sideTabId)
    }
  }
  entriesBySideTabId.set(link.sideTabId, { ...link, minimized: false })
  saveToStorage()
  emit()
}

export function setNativeChatSideChatMinimized(sideTabId: string, minimized: boolean): void {
  const existing = entriesBySideTabId.get(sideTabId)
  if (!existing || existing.minimized === minimized) {
    return
  }
  entriesBySideTabId.set(sideTabId, { ...existing, minimized })
  saveToStorage()
  emit()
}

export function setNativeChatSideChatWorking(sideTabId: string, working: boolean): void {
  const had = workingBySideTabId.has(sideTabId)
  if (had === working) {
    return
  }
  if (working) {
    workingBySideTabId.add(sideTabId)
  } else {
    workingBySideTabId.delete(sideTabId)
  }
  emit()
}

export function promoteNativeChatSideChat(sideTabId: string): void {
  const removed = entriesBySideTabId.delete(sideTabId)
  const removedWorking = workingBySideTabId.delete(sideTabId)
  if (!removed && !removedWorking) {
    return
  }
  saveToStorage()
  emit()
}

export function getNativeChatSideChatEntry(sideTabId: string): NativeChatSideChatLink | undefined {
  const entry = liveEntry(
    useAppStore.getState().unifiedTabsByWorktree,
    entriesBySideTabId.get(sideTabId)
  )
  return entry ? toLink(entry) : undefined
}

export function getNativeChatSideChatForSource(
  sourceTabId: string
): NativeChatSideChatLink | undefined {
  const byWorktree = useAppStore.getState().unifiedTabsByWorktree
  for (const entry of entriesBySideTabId.values()) {
    if (entry.sourceTabId === sourceTabId && liveEntry(byWorktree, entry)) {
      return toLink(entry)
    }
  }
  return undefined
}

export function isMinimizedSideChatTab(tabId: string): boolean {
  const entry = liveEntry(
    useAppStore.getState().unifiedTabsByWorktree,
    entriesBySideTabId.get(tabId)
  )
  return entry?.minimized === true
}

export function useNativeChatSideChatVersion(): number {
  return useSyncExternalStore(subscribe, getVersion, getVersion)
}

export function useNativeChatSideChatEntry(sideTabId: string): NativeChatSideChatLink | undefined {
  const snapshotVersion = useSyncExternalStore(subscribe, getVersion, getVersion)
  const alive = useAppStoreKey('unifiedTabsByWorktree', (byWorktree) =>
    recomputeOn(
      [snapshotVersion, sideTabId],
      () => liveEntry(byWorktree, entriesBySideTabId.get(sideTabId)) !== undefined
    )
  )
  return recomputeOn([snapshotVersion, sideTabId, alive], () => {
    if (!alive) {
      return undefined
    }
    const entry = entriesBySideTabId.get(sideTabId)
    return entry ? toLink(entry) : undefined
  })
}

export function useNativeChatSideChatForSource(
  sourceTabId: string
): NativeChatSideChatLink | undefined {
  const snapshotVersion = useSyncExternalStore(subscribe, getVersion, getVersion)
  const sideTabId = useAppStoreKey('unifiedTabsByWorktree', (byWorktree) =>
    recomputeOn([snapshotVersion, sourceTabId], () => {
      for (const entry of entriesBySideTabId.values()) {
        if (entry.sourceTabId === sourceTabId && liveEntry(byWorktree, entry)) {
          return entry.sideTabId
        }
      }
      return undefined
    })
  )
  return recomputeOn([snapshotVersion, sideTabId], () => {
    if (!sideTabId) {
      return undefined
    }
    const entry = entriesBySideTabId.get(sideTabId)
    return entry ? toLink(entry) : undefined
  })
}

export function useIsMinimizedSideChatTab(tabId: string): boolean {
  const snapshotVersion = useSyncExternalStore(subscribe, getVersion, getVersion)
  return useAppStoreKey('unifiedTabsByWorktree', (byWorktree) =>
    recomputeOn([snapshotVersion, tabId], () => {
      const entry = liveEntry(byWorktree, entriesBySideTabId.get(tabId))
      return entry?.minimized === true
    })
  )
}

/** Test-only reset helper. */
export function resetNativeChatSideChatRegistryForTests(): void {
  entriesBySideTabId.clear()
  workingBySideTabId.clear()
  if (typeof window !== 'undefined' && window.sessionStorage) {
    window.sessionStorage.removeItem(STORAGE_KEY)
  }
  emit()
}
