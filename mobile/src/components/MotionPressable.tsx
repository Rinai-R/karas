import { useState, type ComponentProps } from 'react'
import type { Pressable } from 'react-native'
import { useReduceMotion } from '../platform/accessibility/use-reduced-motion'
import { cssTransition, MotionPressTarget } from './motion/css-transition'
import { EASE_OUT } from './motion/sheet-motion-values'
import { PRESS_FEEDBACK, pressFeedbackStyle } from './controls/press-feedback'

/** Keep layout, accessibility and long-press handling on the actual touch target. */
export function MotionPressable({
  style,
  onPressIn,
  onPressOut,
  disabled,
  rowFill,
  ...props
}: ComponentProps<typeof Pressable> & { rowFill?: string }) {
  const reduced = useReduceMotion()
  const [held, setHeld] = useState(false)
  const pressed = held && !disabled
  return (
    <MotionPressTarget
      {...props}
      disabled={disabled}
      unstable_pressDelay={props.unstable_pressDelay ?? (rowFill ? 90 : undefined)}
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
        rowFill
          ? pressFeedbackStyle('row', pressed, { fill: rowFill, reduceMotion: reduced })
          : {
              ...cssTransition(
                reduced ? ['opacity'] : ['transform', 'opacity'],
                pressed ? PRESS_FEEDBACK.surface.inMs : PRESS_FEEDBACK.surface.outMs,
                EASE_OUT
              ),
              ...(!reduced && {
                transform: [{ scale: pressed ? PRESS_FEEDBACK.surface.scale : 1 }]
              }),
              ...(pressed && { opacity: PRESS_FEEDBACK.button.opacity })
            }
      ]}
    />
  )
}
