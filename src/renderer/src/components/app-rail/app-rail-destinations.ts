import type { AppState } from '@/store/types'
import { useAppStore } from '@/store/index'
import { panelShown, setPanelShown, sidebarPanels } from './sidebar-panels'
import { navigateFromRail } from './app-rail-navigation'
import { shouldShowPluginsRailPage } from './plugins-rail-page-visibility'
import { APP_RAIL_DESTINATION_IDS, type AppRailDestinationId } from './app-rail-layout'

export { APP_RAIL_DESTINATION_IDS, type AppRailDestinationId } from './app-rail-layout'

export function setRailDestinationShown(id: AppRailDestinationId, shown: boolean): void {
  setPanelShown(useAppStore.getState(), id, shown)
}

function isRailDestinationId(value: string): value is AppRailDestinationId {
  return APP_RAIL_DESTINATION_IDS.some((id) => id === value)
}

/** Shown destinations in rail order, joined into one string so the subscription compares a primitive. */
export const selectShownRailDestinationsKey = (s: Pick<AppState, 'settings'>): string =>
  APP_RAIL_DESTINATION_IDS.filter((id) =>
    id === 'plugins' ? shouldShowPluginsRailPage(s.settings) : panelShown(id, s.settings)
  ).join(',')

export function shownRailDestinationsFromKey(key: string): AppRailDestinationId[] {
  const shown = key.split(',')
  return APP_RAIL_DESTINATION_IDS.filter((id) => shown.includes(id))
}

export const selectCurrentRailDestination = (s: AppState): AppRailDestinationId | null =>
  isRailDestinationId(s.activeView) ? s.activeView : null

/**
 * Open a rail destination. From Settings this runs only after its discard check approves, and Settings closes first so
 * the destination's own Close returns to the view before Settings rather than into Settings. An already-current
 * destination is left as it is: re-opening would reset its page state.
 */
export function activateRailDestination(id: AppRailDestinationId): void {
  navigateFromRail(() => {
    if (useAppStore.getState().activeView === 'settings') {
      useAppStore.getState().closeSettingsPage()
    }
    const state = useAppStore.getState()
    if (state.activeView === id) {
      return
    }
    sidebarPanels[id].open(state)
  })
}
