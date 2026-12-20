import { Easing } from 'react-native-reanimated'
import { EASE_OUT } from '../../components/motion/sheet-motion-values'
import { hostOs } from '../../platform/host-os'
import { spacing } from '../../theme/mobile-theme'

export type HomeTabId = 'bots' | 'computers' | 'automations' | 'settings'

export const HOME_TABS: readonly HomeTabId[] = ['bots', 'computers', 'automations', 'settings']

export function homeDockBottom(safeBottom: number, keyboardHeight: number): number {
  // Android reports the IME above the navigation bar. iOS includes the home indicator.
  const keyboardTop = keyboardHeight + (hostOs() === 'android' ? safeBottom : 0)
  return Math.max(safeBottom, spacing.md, keyboardTop)
}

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
