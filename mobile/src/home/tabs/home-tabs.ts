import { Easing } from 'react-native-reanimated'
import { EASE_OUT } from '../../components/motion/sheet-motion-values'

export type HomeTabId = 'bots' | 'computers' | 'automations' | 'settings'

export const HOME_TABS: readonly HomeTabId[] = ['bots', 'computers', 'automations', 'settings']

// A nested stack can pop back to an existing Home without updating its search params.
// Consume the tap on the next focus, including a cold entry that has to mount Home.
let pendingTab: HomeTabId | undefined

export function requestHomeTab(tab: HomeTabId): void {
  pendingTab = tab
}

export function takeHomeTab(): HomeTabId | undefined {
  const tab = pendingTab
  pendingTab = undefined
  return tab
}

/** M0's strong ease-out, as Reanimated's easing. */
export const HOME_EASE_OUT = Easing.bezier(...EASE_OUT)
