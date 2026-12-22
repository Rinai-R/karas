import type { WindowLayoutCommand } from '../commands/layout-apply-send'

type SplitTarget = { groupId: string } | { tabId: string }

// Main assigns a moved tab's group id. For a new tab the window already knows that id.
const activeTrees = new Map<string, Set<SplitTarget>>()

export function watchGroupSplits(worktreeId: string): () => void {
  const pending = new Set<SplitTarget>()
  activeTrees.set(worktreeId, pending)
  return () => {
    activeTrees.delete(worktreeId)
  }
}

export function expectGroupSplitCommand(worktreeId: string, command: WindowLayoutCommand): void {
  if (command.type === 'splitGroup') {
    expectGroupSplit(worktreeId, { tabId: command.tabId })
  } else if ('split' in command && command.split && 'groupId' in command && command.groupId) {
    expectGroupSplit(worktreeId, { groupId: command.groupId })
  }
}

export function expectGroupSplit(worktreeId: string, target: SplitTarget): void {
  const pending = activeTrees.get(worktreeId)
  if (!pending) {
    return
  }
  pending.add(target)
  window.setTimeout(() => pending.delete(target), 2000)
}

export function takeGroupSplit(
  worktreeId: string,
  groupId: string,
  tabOrder: readonly string[]
): boolean {
  const pending = activeTrees.get(worktreeId)
  if (!pending) {
    return false
  }
  let matched = false
  for (const target of pending) {
    if ('groupId' in target ? target.groupId === groupId : tabOrder.includes(target.tabId)) {
      pending.delete(target)
      matched = true
    }
  }
  return matched
}
