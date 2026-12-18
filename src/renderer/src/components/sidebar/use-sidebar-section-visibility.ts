import { useAppStoreFields, useAppStoreKey } from '@/store/use-app-store-keys'
import { appStoreActions } from '@/store/actions'
import { PROJECTS_SECTION_GROUP_KEY } from '../../../../shared/sidebar-list/sections/group-keys'
import { selectSidebarBotsShown } from './worktree-list/navigation/sidebar-keyboard-cycle-state'

/** Reads Bots vs Projects section visibility and fold state for the main left sidebar. */
export function useSidebarSectionVisibility({
  setScoped,
  projectScoped
}: {
  setScoped: boolean
  projectScoped: boolean
}): {
  botsShown: boolean
  hideProjectsSection: boolean
  projectsCollapsed: boolean
  projectsFirst: boolean
  setProjectsFirst: typeof appStoreActions.setSidebarProjectsFirst
} {
  const projectsFirst = useAppStoreKey('sidebarProjectsFirst')
  const setProjectsFirst = appStoreActions.setSidebarProjectsFirst
  // One reading with the workspace shortcut, which must know a Projects fold applies before Bots mounts.
  const botsShown = useAppStoreFields(
    ['sidebarBody', 'settings', 'orcaProfileAuthStatus'],
    (s) => !setScoped && selectSidebarBotsShown(s)
  )
  const hideProjectsSection = useAppStoreKey(
    'botSidebarView',
    (v) => botsShown && !projectScoped && v.hideProjectsSection === true
  )
  const projectsCollapsed = useAppStoreKey(
    'collapsedGroups',
    (g) => hideProjectsSection || (botsShown && g.has(PROJECTS_SECTION_GROUP_KEY))
  )
  return {
    botsShown,
    hideProjectsSection,
    projectsCollapsed,
    projectsFirst,
    setProjectsFirst
  }
}
