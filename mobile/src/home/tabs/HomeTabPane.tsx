import { useEffect, type ReactNode } from 'react'
import { StyleSheet } from 'react-native'
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming
} from 'react-native-reanimated'
import { AgentSpinnerActiveContext } from '../../agents/presentation/agent-spinner-visibility'
import { useReduceMotion } from '../../platform/accessibility/use-reduced-motion'

// Match both fades. The steeper control curve can finish in one busy Android frame.
const PAGE_FADE = { duration: 200, easing: Easing.out(Easing.quad) }

export function HomeTabPane(props: {
  visible: boolean
  direction: number
  spinnerActive: boolean
  children: ReactNode
}) {
  const reduced = useReduceMotion()
  const opacity = useSharedValue(0)
  const { visible, direction } = props
  useEffect(() => {
    opacity.set(reduced ? Number(visible) : withTiming(Number(visible), PAGE_FADE))
  }, [opacity, reduced, visible])
  const motion = useAnimatedStyle(
    () => ({
      opacity: opacity.get(),
      transform: [
        { translateX: reduced ? 0 : (1 - opacity.get()) * direction * (visible ? 18 : -18) }
      ]
    }),
    [opacity, reduced, direction, visible]
  )
  return (
    <Animated.View
      style={[StyleSheet.absoluteFill, motion]}
      pointerEvents={visible ? 'auto' : 'none'}
      aria-hidden={!visible}
      importantForAccessibility={visible ? 'auto' : 'no-hide-descendants'}
    >
      <AgentSpinnerActiveContext value={props.spinnerActive}>
        {props.children}
      </AgentSpinnerActiveContext>
    </Animated.View>
  )
}
