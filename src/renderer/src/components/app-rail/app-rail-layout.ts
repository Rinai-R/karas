import type { GlobalSettings } from '../../../../shared/settings/global-settings-types'
import type { TopLevelView } from '../../../../shared/ui-chrome/ui-chrome-types'
import type { UISlice } from '@/store/slices/ui/ui-slice-contract'

/** The workspace list column; rail items that fill it point here with aria-controls. */
export const WORKSPACE_LIST_REGION_ID = 'workspace-list-region'

type AppRailSettingsState = {
  sidebarOpen?: boolean
  activeView?: TopLevelView
  settings: Pick<GlobalSettings, 'experimentalAppRail' | 'appRailAutoHide'> | null
}

/** Tool pages share the workspace sidebar. */
export const APP_RAIL_DESTINATION_IDS = [
  'tasks',
  'automations',
  'artifacts',
  'skills',
  'plugins',
  'mobile'
] as const
export type AppRailDestinationId = (typeof APP_RAIL_DESTINATION_IDS)[number]

type AppRailPageState = AppRailSettingsState & Pick<UISlice, 'activeView'>

export const showsWorkspaceSidebarForView = (v: TopLevelView): boolean =>
  v !== 'settings' && v !== 'activity' && v !== 'space'

export function selectWorkspaceListOpen(
  state: AppRailPageState & Pick<UISlice, 'sidebarOpen'>
): boolean {
  return state.sidebarOpen
}

/** The sidebar is the only left column, including on tool pages. */
export function selectLeftColumnWidth(
  state: AppRailPageState & Pick<UISlice, 'sidebarOpen' | 'sidebarWidth'>
): number {
  return isWorkspaceSidebarVisible(state.activeView, state.sidebarOpen) ? state.sidebarWidth : 0
}

export const isWorkspaceSidebarVisible = (
  activeView: TopLevelView,
  sidebarOpen: boolean
): boolean => sidebarOpen && showsWorkspaceSidebarForView(activeView)
