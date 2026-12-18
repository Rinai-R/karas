import type { ReactNode } from 'react'
import { View } from 'react-native'
import { useSoftKeyboard } from '../../platform/keyboard/keyboard-occlusion'
import { AgentSpinnerActiveContext } from '../../agents/presentation/agent-spinner-visibility'
import { MotionView, cssTransition } from '../../components/motion/css-transition'
import { EASE_OUT } from '../../components/motion/sheet-motion-values'
import { useReduceMotion } from '../../platform/accessibility/use-reduced-motion'
import { themedStyleSheet, useThemedStyles } from '../../theme/themed-styles'
export function HomeTabPane(props: {
  visible: boolean
  spinnerActive: boolean
  children: ReactNode
}) {
  const styles = useThemedStyles(stylesSheet)
  const reduced = useReduceMotion()
  return (
    <MotionView
      style={[
        props.visible ? styles.fill : styles.hidden,
        {
          opacity: props.visible ? 1 : 0,
          ...cssTransition(['opacity'], props.visible && !reduced ? 120 : 0, EASE_OUT)
        }
      ]}
    >
      <AgentSpinnerActiveContext value={props.spinnerActive}>
        {props.children}
      </AgentSpinnerActiveContext>
    </MotionView>
  )
}

// The keyboard covers the tab bar, so it steps out and a tab's bottom search bar sits right on the keyboard.
export function HomeTabBarUnderKeyboard(props: { focused: boolean; children: ReactNode }) {
  const styles = useThemedStyles(stylesSheet)
  const keyboardUp = useSoftKeyboard().visible
  // Hidden, not unmounted, so its badges don't replay their entrance; a keyboard above Home leaves it be.
  return <View style={props.focused && keyboardUp && styles.hidden}>{props.children}</View>
}
const stylesSheet = themedStyleSheet(() => ({ fill: { flex: 1 }, hidden: { display: 'none' } }))
