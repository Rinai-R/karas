import type { WorkspaceWorker } from './bot-workspace-rows'
import type { Filter } from './BotWorkspaceHeader'
export function filteredWorkers(
  selected: WorkspaceWorker[],
  status: Filter | null,
  query: string,
  remaining: number,
  expanded: boolean
) {
  const active: WorkspaceWorker[] = []
  const history: WorkspaceWorker[] = []
  const coordinators = new Set<string>()
  const counts = { 'needs-you': 0, running: 0, finished: query ? 0 : remaining }
  for (const entry of selected) {
    if (entry.status === 'done' || entry.status === 'failed') {
      history.push(entry)
      counts.finished++
    } else {
      if (entry.status === 'needs-you' || entry.status === 'running') {
        counts[entry.status]++
      }
      if (!status || status === entry.status) {
        active.push(entry)
        if (entry.status === 'needs-you' && entry.worker.dispatchId) {
          coordinators.add(entry.coordinator)
        }
      }
    }
  }
  const foldHistory = !status && !query && active.length > 0 && counts.finished > 0
  const showHistory = status === 'finished' || (!status && (!foldHistory || expanded))
  const items: (WorkspaceWorker | 'archive')[] = [...active]
  if (foldHistory) {
    items.push('archive')
  }
  if (showHistory) {
    items.push(...history)
  }
  const visibleCount = active.length + (showHistory && !foldHistory ? counts.finished : 0)
  return {
    counts,
    coordinators,
    showHistory,
    items,
    visibleCount,
    failed: history.some((entry) => entry.status === 'failed')
  }
}
