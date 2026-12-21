import type { UISlice } from '@/store/slices/ui/ui-slice-contract'

export function selectRevealCurrentShown(
  state: Pick<UISlice, 'activeView' | 'sidebarOpen'>
): boolean {
  return state.activeView === 'terminal' && state.sidebarOpen
}
