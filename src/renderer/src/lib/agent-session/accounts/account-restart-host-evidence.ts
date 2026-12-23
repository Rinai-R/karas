import { resolveTerminalTeardownOwner } from '@/store/terminals/sleep/terminal-teardown-owner'
import type { TerminalPtyOwner } from '@/lib/workspace/ownership/terminal-worktree-route'
import type { AppState } from '@/store/types'
import { callRuntimeRpc } from '@/runtime/rpc/calls/runtime-rpc-call'
import { toRuntimeWorktreeSelector } from '@/runtime/rpc/targets/runtime-worktree-selector'
import type {
  RuntimeTerminalAttention,
  RuntimeTerminalListResultWithoutPreview,
  RuntimeTerminalSummaryWithoutPreview
} from '../../../../../shared/terminal/runtime/runtime-terminal-contracts'
import { resolveTerminalPtyOwner } from '../../workspace/ownership/terminal-worktree-route'
import { getEntryTabId } from './account-restart-idle'

export type HostPtyEvidence = {
  runtimeLivePtyIdsByWorktreeId: Record<string, string[]>
  runtimeLivenessRequiredWorktreeIds: string[]
  /** Per worktree, keyed by its host's PTY id: two hosts can reuse one PTY id. Only hosts that report attention contribute. */
  attentionByWorktreeId: Record<string, Record<string, RuntimeTerminalAttention>>
}

function resolveAccountRestartOwner(
  state: AppState,
  worktreeId: string
): AccountRestartRuntimeOwner {
  const worktreeOwner = resolveTerminalPtyOwner(state, worktreeId)
  if (worktreeOwner.kind !== 'ambiguous') {
    return toAccountRestartRuntimeOwner(worktreeOwner, [])
  }
  const ptyIds = (state.tabsByWorktree[worktreeId] ?? []).flatMap(
    (tab) => state.ptyIdsByTabId[tab.id] ?? []
  )
  return toAccountRestartRuntimeOwner(worktreeOwner, ptyIds)
}

/** Worktree → owning runtime; `null` means liveness is required but no host can be asked. */
function getRuntimeLivenessTargetWorktrees(
  state: AppState,
  worktreeId: string
): Map<string, string | null> {
  const targets = new Map<string, string | null>()
  const owner = resolveAccountRestartOwner(state, worktreeId)
  if (owner.kind !== 'non-runtime') {
    targets.set(worktreeId, owner.kind === 'runtime' ? owner.environmentId : null)
  }
  return targets
}

function getTypedRuntimePtyId(terminal: RuntimeTerminalSummaryWithoutPreview): string | null {
  if (terminal.ptyId) {
    return terminal.ptyId
  }
  if (terminal.tabId.startsWith('pty:') && terminal.tabId === terminal.leafId) {
    return terminal.tabId.slice('pty:'.length) || null
  }
  return null
}

export async function collectHostPtyEvidence(
  state: AppState,
  targetWorktreeId: string
): Promise<HostPtyEvidence> {
  const targets = getRuntimeLivenessTargetWorktrees(state, targetWorktreeId)
  const runtimeLivePtyIdsByWorktreeId: Record<string, string[]> = {}
  const runtimeLivenessRequiredWorktreeIds = [...targets.keys()]
  const attentionByWorktreeId: HostPtyEvidence['attentionByWorktreeId'] = {}
  const completedTabIds = new Set<string>()
  for (const entry of state.agentStatusByPaneKey.values()) {
    const tabId = entry?.state === 'done' ? getEntryTabId(entry) : null
    if (tabId) {
      completedTabIds.add(tabId)
    }
  }
  if (completedTabIds.size === 0) {
    return {
      runtimeLivePtyIdsByWorktreeId,
      runtimeLivenessRequiredWorktreeIds,
      attentionByWorktreeId
    }
  }
  const localPtyIds = collectLocalCompletedPtyIds(state, targets, completedTabIds, targetWorktreeId)
  await Promise.all([
    collectLocalTerminalAttention(localPtyIds, attentionByWorktreeId),
    ...[...targets].map(async ([worktreeId, runtimeEnvironmentId]) => {
      if (
        !runtimeEnvironmentId ||
        !state.tabsByWorktree[worktreeId]?.some((tab) => completedTabIds.has(tab.id))
      ) {
        // Skipped owners still require host evidence if an agent completes during this pass.
        return
      }
      try {
        const result = await callRuntimeRpc<RuntimeTerminalListResultWithoutPreview>(
          { kind: 'environment', environmentId: runtimeEnvironmentId },
          'terminal.list',
          {
            worktree: toRuntimeWorktreeSelector(worktreeId),
            limit: 10_000,
            requireFreshPtyLiveness: true,
            includeVisualLayouts: false,
            includePreview: false,
            includeAttention: true
          },
          { timeoutMs: 10_000, background: true }
        )
        if (result.truncated) {
          return
        }
        const ptyIds = new Set<string>()
        const attention: Record<string, RuntimeTerminalAttention> = {}
        for (const terminal of result.terminals) {
          if (!terminal.connected || terminal.worktreeId !== worktreeId) {
            continue
          }
          const ptyId = getTypedRuntimePtyId(terminal)
          if (ptyId) {
            ptyIds.add(ptyId)
            if (terminal.attention) {
              attention[ptyId] = terminal.attention
            }
          }
        }
        runtimeLivePtyIdsByWorktreeId[worktreeId] = [...ptyIds].sort()
        attentionByWorktreeId[worktreeId] = attention
      } catch {
        // Omit stale runtime evidence so the account switch keeps the pane running.
      }
    })
  ])
  return {
    runtimeLivePtyIdsByWorktreeId,
    runtimeLivenessRequiredWorktreeIds,
    attentionByWorktreeId
  }
}

function collectLocalCompletedPtyIds(
  state: AppState,
  runtimeTargets: Map<string, string | null>,
  completedTabIds: Set<string>,
  targetWorktreeId: string
): Map<string, string[]> {
  const worktreeIds = [targetWorktreeId]
  const ptyIdsByWorktreeId = new Map<string, string[]>()
  for (const worktreeId of worktreeIds) {
    const ptyIds = runtimeTargets.has(worktreeId)
      ? []
      : (state.tabsByWorktree[worktreeId] ?? [])
          .filter((tab) => completedTabIds.has(tab.id))
          .flatMap((tab) => state.ptyIdsByTabId[tab.id] ?? [])
    if (ptyIds.length > 0) {
      ptyIdsByWorktreeId.set(worktreeId, ptyIds)
    }
  }
  return ptyIdsByWorktreeId
}

/** This window's own PTYs can also be shown or typed into by paired clients and phones. */
async function collectLocalTerminalAttention(
  ptyIdsByWorktreeId: Map<string, string[]>,
  attentionByWorktreeId: HostPtyEvidence['attentionByWorktreeId']
): Promise<void> {
  if (ptyIdsByWorktreeId.size === 0) {
    return
  }
  try {
    const attention = await window.api.pty.getTerminalAttention(
      [...ptyIdsByWorktreeId.values()].flat()
    )
    for (const [worktreeId, ptyIds] of ptyIdsByWorktreeId) {
      attentionByWorktreeId[worktreeId] = Object.fromEntries(
        ptyIds.flatMap((ptyId) => (attention[ptyId] ? [[ptyId, attention[ptyId]]] : []))
      )
    }
  } catch {
    // No attention evidence leaves only this window's view and input, as before.
  }
}

type AccountRestartRuntimeOwner =
  | { kind: 'runtime'; environmentId: string }
  | { kind: 'non-runtime' }
  | { kind: 'unresolved' }

/** `ptyIds` are the worktree's bound PTYs; they only decide the owner when two hosts publish it. */
function toAccountRestartRuntimeOwner(
  worktreeOwner: TerminalPtyOwner,
  ptyIds: readonly string[]
): AccountRestartRuntimeOwner {
  if (worktreeOwner.kind !== 'ambiguous') {
    return worktreeOwner
  }
  // Why: two hosts publish this worktree, so only each PTY's own `remote:<env>@@` id names its host.
  const teardownOwner = resolveTerminalTeardownOwner(worktreeOwner, ptyIds)
  if (teardownOwner.kind === 'refused') {
    return { kind: 'unresolved' }
  }
  const environmentId = teardownOwner.runtimeEnvironmentId
  return environmentId ? { kind: 'runtime', environmentId } : { kind: 'non-runtime' }
}
