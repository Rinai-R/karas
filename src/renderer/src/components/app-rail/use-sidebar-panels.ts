import { useAppStoreFields, useAppStoreKey } from '@/store/use-app-store-keys'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { selectSidebarBotsShown } from '../sidebar/worktree-list/navigation/sidebar-keyboard-cycle-state'
import { availableSidebarPanels, panelShown } from './sidebar-panels'

export function useSidebarPanels() {
  const settings = useAppStoreKey('settings')
  const projectsAllowed = useAppStoreFields(
    ['sidebarBody', 'settings', 'orcaProfileAuthStatus'],
    selectSidebarBotsShown
  )
  const projectsHidden = useAppStoreKey(
    'botSidebarView',
    (view) => view.hideProjectsSection === true
  )
  const available = availableSidebarPanels(settings, isWebClientLocation(), projectsAllowed)
  const shown = available.filter((id) => panelShown(id, settings, projectsHidden))
  return { available, shown }
}
