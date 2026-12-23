import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const storeState: {
  deleteStateByWorktreeId: Record<string, unknown>
  terminalLayoutsByTabId: Record<string, { ptyIdsByLeafId?: Record<string, string> }>
  ptyIdsByTabId: Record<string, string[]>
  worktreesByRepo: Record<string, unknown[]>
  detectedWorktreesByRepo: Record<string, unknown[]>
  folderWorkspaces: unknown[]
  projectGroups: unknown[]
  repos: unknown[]
} = vi.hoisted(() => ({
  deleteStateByWorktreeId: {},
  terminalLayoutsByTabId: {},
  ptyIdsByTabId: {},
  worktreesByRepo: {},
  detectedWorktreesByRepo: {},
  folderWorkspaces: [],
  projectGroups: [],
  repos: []
}))

vi.mock('@/store/index', () => ({ useAppStore: { getState: () => storeState } }))
vi.mock('@/store', () => ({ useAppStore: { getState: () => storeState } }))
vi.mock('@/hooks/ipc-events/agent-status/agent-status-startup-snapshot', () => ({
  isAgentStatusStartupSnapshotReady: () => true,
  awaitAgentStatusStartupSnapshot: async () => {}
}))
vi.mock('@/runtime/hosts/connections/resume-host-automatic-restores', () => ({
  canResumeHostAutomaticRestores: async () => false,
  resumeHostAutomaticRestores: async () => {}
}))

import { installSpawnDeferredSleep } from '../spawn/spawn-deferred-sleep'
import { startDeferredSessionReattach } from './deferred-session-reattach-connect'
import type { ConnectPanePtySession } from '../connect-pane-pty-session'

const WORKTREE = 'repo::/wt'
const TAB_ID = 'tab-1'
const LEAF_ID = '11111111-1111-4111-8111-111111111111'
const PANE_KEY = `${TAB_ID}:${LEAF_ID}`
const PRESERVED_SESSION_ID = 'pty-preserved-1'

function makeSession(
  connect: ReturnType<typeof vi.fn>,
  visible: boolean,
  paneId = 1,
  leafId = LEAF_ID
) {
  const isVisibleRef = { current: visible }
  const transport = {
    connect,
    getPtyId: () => null,
    isConnected: () => false
  }
  const paneTransportsRef = { current: new Map([[paneId, transport]]) }
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: tests the deferral and live-attach state transitions on the session bag.
  const session = {
    pane: { id: paneId, leafId },
    cacheKey: `${TAB_ID}:${leafId}`,
    pendingSpawnKey: `${TAB_ID}:${leafId}`,
    runtimeEnvironmentId: null,
    paneIdentityEnv: { KARAS_PANE_KEY: PANE_KEY },
    tabGeneration: 1,
    transportStreamGeneration: 1,
    cols: 80,
    rows: 24,
    disposed: false,
    waitTeardowns: [],
    transport,
    deps: {
      worktreeId: WORKTREE,
      tabId: TAB_ID,
      isVisibleRef,
      paneTransportsRef,
      clearTabPtyId: vi.fn()
    },
    shouldDeclareHiddenAtSpawn: () => !isVisibleRef.current,
    beginReattachLiveDataDeferral: vi.fn(),
    finishReattachLiveDataDeferral: vi.fn(),
    settlePaneAttachAttempt: vi.fn(),
    reportError: vi.fn(),
    handleReattachResult: vi.fn(async () => true),
    captureTransportOutputCallbacks: () => ({
      generation: 1,
      launchContext: {},
      callbacks: {
        onData: () => {},
        onExit: () => {},
        onError: () => {},
        onSpawnDeferred: (reason: string) => {
          session.pendingSpawnDeferral = reason
        }
      }
    })
  } as unknown as ConnectPanePtySession
  installSpawnDeferredSleep(session)
  return { session, isVisibleRef }
}

describe('deferred dead-session reattach', () => {
  const originalWindow = globalThis.window

  beforeEach(() => {
    storeState.terminalLayoutsByTabId = {}
    storeState.ptyIdsByTabId = {}
    vi.clearAllMocks()
  })

  afterEach(() => {
    globalThis.window = originalWindow
  })

  it('keeps the same pane and PTY identity when the host defers a hidden reattach', async () => {
    let attempt = 0
    const connect = vi.fn(
      async (opts: { callbacks: { onSpawnDeferred?: (r: string) => void } }) => {
        attempt += 1
        if (attempt === 1) {
          opts.callbacks.onSpawnDeferred?.('live_cap')
          return undefined
        }
        return { id: PRESERVED_SESSION_ID }
      }
    )

    const { session } = makeSession(connect, false)
    session.runtimeEnvironmentId = 'remote-env-1'
    startDeferredSessionReattach(session, PRESERVED_SESSION_ID)
    await vi.waitFor(() => expect(session.deferredSpawn).not.toBeNull())

    await session.resumeDeferredSpawn()
    expect(connect).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({
        sessionId: PRESERVED_SESSION_ID,
        replacementShellEnv: { KARAS_PANE_KEY: PANE_KEY }
      })
    )
    expect(connect).toHaveBeenNthCalledWith(
      2,
      expect.objectContaining({
        sessionId: PRESERVED_SESSION_ID,
        replacementShellEnv: { KARAS_PANE_KEY: PANE_KEY }
      })
    )
    session.disposeSpawnDeferral()
  })
})
