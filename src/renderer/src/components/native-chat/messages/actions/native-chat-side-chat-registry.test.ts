// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAppStore } from '@/store'
import type { Tab } from '../../../../../../shared/workspace-layout/tab-groups/tab-types'
import {
  closeNativeChatSideChat,
  minimizeNativeChatSideChat,
  restoreNativeChatSideChat
} from './native-chat-side-chat-actions'
import {
  getNativeChatSideChatEntry,
  getNativeChatSideChatForSource,
  isMinimizedSideChatTab,
  promoteNativeChatSideChat,
  registerNativeChatSideChat,
  resetNativeChatSideChatRegistryForTests,
  setNativeChatSideChatMinimized,
  setNativeChatSideChatWorking
} from './native-chat-side-chat-registry'

const moveTabToGroup = vi.fn((..._args: unknown[]) => 'moved' as const)
const moveTabToNewPaneColumn = vi.fn((..._args: unknown[]) => 'moved' as const)

vi.mock('../../../tab-bar/pane-actions/tab-move-to-pane-column', () => ({
  moveTabToGroup: (...args: unknown[]) => moveTabToGroup(...args),
  moveTabToNewPaneColumn: (...args: unknown[]) => moveTabToNewPaneColumn(...args)
}))

const WT = 'wt-1'
const SOURCE_TAB = 'tab-main'
const SIDE_TAB = 'tab-side'

function makeChatTab(id: string, groupId: string, entityId: string): Tab {
  return {
    id,
    entityId,
    worktreeId: WT,
    contentType: 'agent-session',
    label: id,
    customLabel: null,
    color: null,
    sortOrder: 0,
    createdAt: 1,
    groupId
  }
}

describe('native-chat-side-chat-registry', () => {
  const activateTab = vi.fn<ReturnType<typeof useAppStore.getState>['activateTab']>()

  beforeEach(() => {
    resetNativeChatSideChatRegistryForTests()
    moveTabToGroup.mockClear()
    moveTabToNewPaneColumn.mockClear()
    activateTab.mockClear()
    useAppStore.setState({
      activateTab,
      unifiedTabsByWorktree: {
        [WT]: [
          makeChatTab(SOURCE_TAB, 'g-left', 'sess-main'),
          makeChatTab(SIDE_TAB, 'g-right', 'sess-side')
        ]
      },
      layoutByWorktree: {
        [WT]: { type: 'leaf', groupId: 'g-left' }
      }
    })
  })

  afterEach(() => {
    resetNativeChatSideChatRegistryForTests()
  })

  it('registers, tracks working state, minimizes back to source group, and restores to right split', () => {
    registerNativeChatSideChat({
      sourceTabId: SOURCE_TAB,
      worktreeId: WT,
      sideTabId: SIDE_TAB,
      sessionId: 'sess-side'
    })
    expect(getNativeChatSideChatForSource(SOURCE_TAB)?.sideTabId).toBe(SIDE_TAB)
    expect(getNativeChatSideChatEntry(SIDE_TAB)?.minimized).toBe(false)

    setNativeChatSideChatWorking(SIDE_TAB, true)
    expect(getNativeChatSideChatForSource(SOURCE_TAB)?.working).toBe(true)

    expect(minimizeNativeChatSideChat(SIDE_TAB)).toBe(true)
    expect(getNativeChatSideChatEntry(SIDE_TAB)?.minimized).toBe(true)
    expect(moveTabToGroup).toHaveBeenCalledWith(
      { worktreeId: WT, unifiedTabId: SIDE_TAB, groupId: 'g-left' },
      undefined,
      expect.any(Object)
    )
    expect(activateTab).toHaveBeenCalledWith(SOURCE_TAB, { worktreeId: WT })

    // Simulate the moved tab now sitting inside g-left (preserving Tab.sideChat metadata)
    const currentTabs = useAppStore.getState().unifiedTabsByWorktree[WT] ?? []
    useAppStore.setState({
      unifiedTabsByWorktree: {
        [WT]: currentTabs.map((tab) => (tab.id === SIDE_TAB ? { ...tab, groupId: 'g-left' } : tab))
      }
    })
    activateTab.mockClear()

    expect(restoreNativeChatSideChat(SOURCE_TAB)).toBe(true)
    expect(getNativeChatSideChatEntry(SIDE_TAB)?.minimized).toBe(false)
    expect(moveTabToNewPaneColumn).toHaveBeenCalledWith(
      expect.objectContaining({
        worktreeId: WT,
        unifiedTabId: SIDE_TAB,
        groupId: 'g-left',
        direction: 'right'
      })
    )
    expect(activateTab).toHaveBeenCalledWith(SIDE_TAB, { worktreeId: WT })
  })

  it('promotes to regular tab or closes and refocuses the main chat', () => {
    registerNativeChatSideChat({
      sourceTabId: SOURCE_TAB,
      worktreeId: WT,
      sideTabId: SIDE_TAB,
      sessionId: 'sess-side'
    })
    promoteNativeChatSideChat(SIDE_TAB)
    expect(getNativeChatSideChatEntry(SIDE_TAB)).toBeUndefined()
    expect(getNativeChatSideChatForSource(SOURCE_TAB)).toBeUndefined()

    registerNativeChatSideChat({
      sourceTabId: SOURCE_TAB,
      worktreeId: WT,
      sideTabId: SIDE_TAB,
      sessionId: 'sess-side'
    })
    const closeTab = vi.fn()
    closeNativeChatSideChat(SIDE_TAB, closeTab)
    expect(closeTab).toHaveBeenCalledWith(SIDE_TAB)
    expect(getNativeChatSideChatEntry(SIDE_TAB)).toBeUndefined()
    expect(activateTab).toHaveBeenCalledWith(SOURCE_TAB, { worktreeId: WT })
  })

  it('auto-prunes when the side chat tab is closed externally', () => {
    registerNativeChatSideChat({
      sourceTabId: SOURCE_TAB,
      worktreeId: WT,
      sideTabId: SIDE_TAB,
      sessionId: 'sess-side'
    })
    useAppStore.setState({
      unifiedTabsByWorktree: {
        [WT]: [makeChatTab(SOURCE_TAB, 'g-left', 'sess-main')]
      }
    })
    expect(getNativeChatSideChatEntry(SIDE_TAB)).toBeUndefined()
    expect(getNativeChatSideChatForSource(SOURCE_TAB)).toBeUndefined()
  })

  it('unhides a minimized side chat when its main source tab is closed', () => {
    registerNativeChatSideChat({
      sourceTabId: SOURCE_TAB,
      worktreeId: WT,
      sideTabId: SIDE_TAB,
      sessionId: 'sess-side'
    })
    setNativeChatSideChatMinimized(SIDE_TAB, true)
    expect(isMinimizedSideChatTab(SIDE_TAB)).toBe(true)

    useAppStore.setState({
      unifiedTabsByWorktree: {
        [WT]: [makeChatTab(SIDE_TAB, 'g-left', 'sess-side')]
      }
    })

    expect(isMinimizedSideChatTab(SIDE_TAB)).toBe(false)
    expect(getNativeChatSideChatEntry(SIDE_TAB)).toBeUndefined()
    // Verify dead entries are pruned from sessionStorage so reloads do not resurrect them.
    const persisted = window.sessionStorage.getItem('orca.native-chat.side-chat.links.v1')
    expect(persisted).toBe('[]')
  })
})
