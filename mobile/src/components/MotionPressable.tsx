import { useState, type ComponentProps } from 'react'
import { Pressable } from 'react-native'
import Animated from 'react-native-reanimated'
import { useReduceMotion } from '../platform/accessibility/use-reduced-motion'
import { cssTransition } from './motion/css-transition'
import { EASE_OUT } from './motion/sheet-motion-values'
import { PRESS_FEEDBACK } from './controls/press-feedback'

const AnimatedPressable = Animated.createAnimatedComponent(Pressable)

/** Keep layout, accessibility and long-press handling on the actual touch target. */
export function MotionPressable({
  style,
  onPressIn,
  onPressOut,
  disabled,
  ...props
}: ComponentProps<typeof Pressable>) {
  const reduced = useReduceMotion()
  const [held, setHeld] = useState(false)
  const pressed = held && !disabled
  return (
    <AnimatedPressable
      {...props}
      disabled={disabled}
      onPressIn={(event) => {
        setHeld(true)
        onPressIn?.(event)
      }}
      onPressOut={(event) => {
        setHeld(false)
        onPressOut?.(event)
      }}
      style={[
        typeof style === 'function' ? style({ pressed }) : style,
        {
          ...cssTransition(['transform', 'opacity'], pressed ? 100 : 140, EASE_OUT),
          ...(!reduced && { transform: [{ scale: pressed ? PRESS_FEEDBACK.surface.scale : 1 }] }),
          ...(pressed && { opacity: PRESS_FEEDBACK.button.opacity })
        }
      ]}
    />
  )
}
