import { afterEach, describe, expect, it } from 'vitest'
import type { RuntimeMobileSessionTabsResult } from '../../../../../shared/remote-runtime/session-graph/runtime-session-contracts'
import { toRemoteRuntimePtyId } from '../../../../../shared/remote-runtime/remote-runtime-pty-id'
import { toWebTerminalSurfaceTabId } from '../../../../../shared/workspace-layout/terminal-surface-id'
import {
  applyHostSleptTerminals,
  resetHostSleptTerminalsForTests
} from '@/components/terminal-pane/pty-transport/remote-runtime/attachment/host-slept-terminals'
import { buildMirroredTerminalTabs } from './terminal-build'

const pendingSurface = (parentTabId: string, leafId: string) => ({
  type: 'terminal',
  id: `${parentTabId}::${leafId}`,
  parentTabId,
  leafId,
  title: 'Terminal',
  isActive: true,
  status: 'pending-handle',
  terminal: null
})

const makeSnapshot = (tabs: ReturnType<typeof pendingSurface>[]): RuntimeMobileSessionTabsResult =>
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: only the terminal surface fields the build reads.
  ({ worktree: 'ws', tabs }) as unknown as RuntimeMobileSessionTabsResult

afterEach(() => {
  resetHostSleptTerminalsForTests()
})

describe('buildMirroredTerminalTabs', () => {
  it('drops host-slept panes from live activity while keeping briefly pending panes live', () => {
    const shellTab = toWebTerminalSurfaceTabId('shell')
    const pendingTab = toWebTerminalSurfaceTabId('pending')
    const sleptShellPtyId = toRemoteRuntimePtyId('term-shell', 'env')
    const pendingPtyId = toRemoteRuntimePtyId('term-pending', 'env')

    applyHostSleptTerminals('env', {
      type: 'worktreeTerminalSleepState',
      worktreeId: 'ws',
      generation: 1,
      phase: 'committed',
      ptyIds: ['pty-shell'],
      terminalHandles: ['term-shell']
    })

    const layout = (ptyId: string) => ({
      root: { type: 'leaf' as const, leafId: 'leaf' },
      activeLeafId: 'leaf',
      expandedLeafId: null,
      ptyIdsByLeafId: { leaf: ptyId }
    })

    const snapshot = makeSnapshot([
      pendingSurface('shell', 'leaf'),
      pendingSurface('pending', 'leaf')
    ])

    const byId = new Map(
      buildMirroredTerminalTabs(
        snapshot,
        'env',
        new Map(),
        {
          [shellTab]: layout(sleptShellPtyId),
          [pendingTab]: layout(pendingPtyId)
        },
        {
          [shellTab]: [sleptShellPtyId],
          [pendingTab]: [pendingPtyId]
        },
        0,
        1
      ).map((entry) => [entry.tab.id, entry])
    )

    expect(byId.get(shellTab)?.ptyIds).toEqual([])
    expect(byId.get(shellTab)?.tab.ptyId).toBe(sleptShellPtyId)
    expect(byId.get(pendingTab)?.ptyIds).toEqual([pendingPtyId])

    // Once woken, a reused handle briefly going pending is no longer treated as slept.
    applyHostSleptTerminals('env', {
      type: 'worktreeTerminalSleepState',
      worktreeId: 'ws',
      generation: 1,
      phase: 'woken',
      ptyIds: ['pty-shell'],
      terminalHandles: ['term-shell']
    })
    const afterWake = new Map(
      buildMirroredTerminalTabs(
        makeSnapshot([pendingSurface('shell', 'leaf')]),
        'env',
        new Map(),
        { [shellTab]: layout(sleptShellPtyId) },
        { [shellTab]: [sleptShellPtyId] },
        0,
        2
      ).map((entry) => [entry.tab.id, entry])
    )
    expect(afterWake.get(shellTab)?.ptyIds).toEqual([sleptShellPtyId])
  })

  it('drops only the slept pane in a split tab while preserving non-slept siblings', () => {
    const splitTab = toWebTerminalSurfaceTabId('split')
    const ptyA = toRemoteRuntimePtyId('term-a', 'env')
    const ptyB = toRemoteRuntimePtyId('term-b', 'env')
    applyHostSleptTerminals('env', {
      type: 'worktreeTerminalSleepState',
      worktreeId: 'ws',
      generation: 1,
      phase: 'committed',
      ptyIds: ['pty-a'],
      terminalHandles: ['term-a']
    })
    const snapshot = makeSnapshot([pendingSurface('split', 'a'), pendingSurface('split', 'b')])

    const [entry] = buildMirroredTerminalTabs(
      snapshot,
      'env',
      new Map(),
      {
        [splitTab]: {
          root: {
            type: 'split',
            direction: 'horizontal',
            ratio: 0.5,
            first: { type: 'leaf', leafId: 'a' },
            second: { type: 'leaf', leafId: 'b' }
          },
          activeLeafId: 'a',
          expandedLeafId: null,
          ptyIdsByLeafId: { a: ptyA, b: ptyB }
        }
      },
      { [splitTab]: [ptyA, ptyB] },
      0,
      1
    )

    expect(entry?.ptyIds).toEqual([ptyB])
  })
})
