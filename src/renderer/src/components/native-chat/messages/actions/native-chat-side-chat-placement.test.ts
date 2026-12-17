// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAppStore } from '@/store'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../../../shared/execution-host/execution-host'
import type { Tab } from '../../../../../../shared/workspace-layout/tab-groups/tab-types'
import { beginNativeChatSideChatPlacement } from './native-chat-side-chat-placement'
import {
  getNativeChatSideChatEntry,
  getNativeChatSideChatForSource,
  resetNativeChatSideChatRegistryForTests
} from './native-chat-side-chat-registry'

const WT = 'wt-1'
const GROUP_LEFT = 'g-left'
const SOURCE_TAB = 'tab-main'
const OTHER_TAB = 'tab-other'
const SIDE_TAB = 'tab-side'
const SIDE_SESSION = 'sess-side'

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
    groupId,
    executionHostId: LOCAL_EXECUTION_HOST_ID
  }
}

describe('beginNativeChatSideChatPlacement', () => {
  const activateTab = vi.fn<ReturnType<typeof useAppStore.getState>['activateTab']>()

  beforeEach(() => {
    vi.useFakeTimers()
    resetNativeChatSideChatRegistryForTests()
    activateTab.mockClear()
    useAppStore.setState({
      activateTab,
      activeWorktreeId: WT,
      workspaceSessionReady: true,
      activeGroupIdByWorktree: { [WT]: GROUP_LEFT },
      groupsByWorktree: {
        [WT]: [
          {
            id: GROUP_LEFT,
            worktreeId: WT,
            activeTabId: SOURCE_TAB,
            tabOrder: [SOURCE_TAB, OTHER_TAB]
          }
        ]
      },
      unifiedTabsByWorktree: {
        [WT]: [
          makeChatTab(SOURCE_TAB, GROUP_LEFT, 'sess-main'),
          makeChatTab(OTHER_TAB, GROUP_LEFT, 'sess-other')
        ]
      },
      layoutByWorktree: {
        [WT]: { type: 'leaf', groupId: GROUP_LEFT }
      }
    })
  })

  afterEach(() => {
    resetNativeChatSideChatRegistryForTests()
    vi.useRealTimers()
  })

  it('still registers the side chat when the user switches tabs after settle() but before the side tab arrives', () => {
    const placement = beginNativeChatSideChatPlacement(WT, SOURCE_TAB)

    // Fork settled while user is still on SOURCE_TAB, but the side tab has not been drawn yet.
    placement.settle({ sessionId: SIDE_SESSION, executionHostId: LOCAL_EXECUTION_HOST_ID })

    // User switches to OTHER_TAB before the remote/slow side tab arrives, retiring placement.
    useAppStore.setState({
      groupsByWorktree: {
        [WT]: [
          {
            id: GROUP_LEFT,
            worktreeId: WT,
            activeTabId: OTHER_TAB,
            tabOrder: [SOURCE_TAB, OTHER_TAB]
          }
        ]
      }
    })

    // Side tab later arrives in unifiedTabsByWorktree.
    useAppStore.setState({
      unifiedTabsByWorktree: {
        [WT]: [
          makeChatTab(SOURCE_TAB, GROUP_LEFT, 'sess-main'),
          makeChatTab(OTHER_TAB, GROUP_LEFT, 'sess-other'),
          makeChatTab(SIDE_TAB, GROUP_LEFT, SIDE_SESSION)
        ]
      }
    })

    // Must be registered in the side-chat registry, while staying in the background (no focus yank).
    expect(getNativeChatSideChatEntry(SIDE_TAB)).toMatchObject({
      sourceTabId: SOURCE_TAB,
      worktreeId: WT,
      sideTabId: SIDE_TAB,
      sessionId: SIDE_SESSION
    })
    expect(getNativeChatSideChatForSource(SOURCE_TAB)?.sideTabId).toBe(SIDE_TAB)
    expect(activateTab).not.toHaveBeenCalled()
  })

  it('registers the side chat when the user switches tabs before settle() and the tab arrives later', () => {
    const placement = beginNativeChatSideChatPlacement(WT, SOURCE_TAB)

    // User switches tabs before settle() even returns.
    useAppStore.setState({
      groupsByWorktree: {
        [WT]: [
          {
            id: GROUP_LEFT,
            worktreeId: WT,
            activeTabId: OTHER_TAB,
            tabOrder: [SOURCE_TAB, OTHER_TAB]
          }
        ]
      }
    })

    placement.settle({ sessionId: SIDE_SESSION, executionHostId: LOCAL_EXECUTION_HOST_ID })

    // Side tab arrives afterwards.
    useAppStore.setState({
      unifiedTabsByWorktree: {
        [WT]: [
          makeChatTab(SOURCE_TAB, GROUP_LEFT, 'sess-main'),
          makeChatTab(OTHER_TAB, GROUP_LEFT, 'sess-other'),
          makeChatTab(SIDE_TAB, GROUP_LEFT, SIDE_SESSION)
        ]
      }
    })

    expect(getNativeChatSideChatEntry(SIDE_TAB)?.sideTabId).toBe(SIDE_TAB)
    expect(activateTab).not.toHaveBeenCalled()
  })

  it('stops watching once the 60s placement expiry elapses without a tab arriving', () => {
    const placement = beginNativeChatSideChatPlacement(WT, SOURCE_TAB)
    placement.settle({ sessionId: SIDE_SESSION, executionHostId: LOCAL_EXECUTION_HOST_ID })

    // Advance past SIDE_CHAT_WATCH_MS (60s) without the tab ever arriving.
    vi.advanceTimersByTime(61_000)

    useAppStore.setState({
      unifiedTabsByWorktree: {
        [WT]: [
          makeChatTab(SOURCE_TAB, GROUP_LEFT, 'sess-main'),
          makeChatTab(OTHER_TAB, GROUP_LEFT, 'sess-other'),
          makeChatTab(SIDE_TAB, GROUP_LEFT, SIDE_SESSION)
        ]
      }
    })

    expect(getNativeChatSideChatEntry(SIDE_TAB)).toBeUndefined()
  })
})
