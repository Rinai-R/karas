import { Easing } from 'react-native-reanimated'
import { EASE_OUT } from '../../components/motion/sheet-motion-values'

export type HomeTabId = 'bots' | 'computers' | 'automations' | 'usage' | 'settings'

export const HOME_TABS: readonly HomeTabId[] = [
  'bots',
  'computers',
  'automations',
  'usage',
  'settings'
]

/** M0's strong ease-out, as Reanimated's easing. */
export const HOME_EASE_OUT = Easing.bezier(...EASE_OUT)
