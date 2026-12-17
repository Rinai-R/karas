import { useSyncExternalStore } from 'react'

export const NATIVE_CHAT_TOOL_FLOW_MODES = ['expanded', 'recent', 'compact'] as const
export type NativeChatToolFlowMode = (typeof NATIVE_CHAT_TOOL_FLOW_MODES)[number]

export const DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE: NativeChatToolFlowMode = 'expanded'
export const RECENT_EXPANDED_TOOL_SLOTS = 2

const STORAGE_KEY = 'orca.nativeChat.toolFlowMode'
const listeners = new Set<() => void>()

function parseMode(raw: string | null): NativeChatToolFlowMode | null {
  if (raw === 'expanded' || raw === 'recent' || raw === 'compact') {
    return raw
  }
  return null
}

function readStoredMode(): NativeChatToolFlowMode {
  try {
    if (typeof window === 'undefined' || !window.localStorage) {
      return DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE
    }
    return parseMode(window.localStorage.getItem(STORAGE_KEY)) ?? DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE
  } catch {
    return DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE
  }
}

let currentMode: NativeChatToolFlowMode = readStoredMode()
let storageBound = false

function emit(): void {
  for (const listener of listeners) {
    listener()
  }
}

function ensureStorageSync(): void {
  if (storageBound || typeof window === 'undefined') {
    return
  }
  storageBound = true
  window.addEventListener('storage', (event) => {
    if (event.key !== STORAGE_KEY) {
      return
    }
    const next = parseMode(event.newValue) ?? DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE
    if (next !== currentMode) {
      currentMode = next
      emit()
    }
  })
}

export function getNativeChatToolFlowMode(): NativeChatToolFlowMode {
  return currentMode
}

export function setNativeChatToolFlowMode(next: NativeChatToolFlowMode): void {
  if (next === currentMode) {
    return
  }
  currentMode = next
  try {
    if (typeof window !== 'undefined' && window.localStorage) {
      window.localStorage.setItem(STORAGE_KEY, next)
    }
  } catch {
    // Storage can reject in restricted contexts; keep the in-memory selection.
  }
  emit()
}

export function nextNativeChatToolFlowMode(mode: NativeChatToolFlowMode): NativeChatToolFlowMode {
  switch (mode) {
    case 'expanded':
      return 'recent'
    case 'recent':
      return 'compact'
    case 'compact':
      return 'expanded'
  }
}

export function subscribeNativeChatToolFlowMode(listener: () => void): () => void {
  ensureStorageSync()
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function useNativeChatToolFlowMode(): NativeChatToolFlowMode {
  return useSyncExternalStore(
    subscribeNativeChatToolFlowMode,
    getNativeChatToolFlowMode,
    () => DEFAULT_NATIVE_CHAT_TOOL_FLOW_MODE
  )
}

export function isExpandedToolFlowMode(mode: NativeChatToolFlowMode | undefined): boolean {
  return mode === 'expanded' || mode === 'recent'
}
