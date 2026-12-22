import { useAppStore } from '@/store/index'
import type { WorktreeNavHistoryViewEntry } from '@/store/slices/ui/workspace-navigation-history'

// Replay via setActiveView: open*Page would mutate previousViewBefore* or duplicate history (navigateToIndex).
export function applyWorktreeNavViewEntry(entry: WorktreeNavHistoryViewEntry): void {
  if (typeof entry === 'string') {
    if (entry === 'automations') {
      // Why: Back/Forward is a user navigation; the page focuses its title once it settles.
      useAppStore.setState({ automationsPageFocusTitleOnOpen: true })
    }
    useAppStore.getState().setActiveView(entry)
    return
  }
  // The page owns its sub-page state and clears this request after applying it.
  useAppStore.setState({
    activeView: 'automations',
    automationsPageLocationRequest: entry.location,
    automationsPageFocusTitleOnOpen: true
  })
}
