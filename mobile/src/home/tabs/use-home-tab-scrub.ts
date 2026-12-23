import { useEffect, useMemo } from 'react'
import { Gesture } from 'react-native-gesture-handler'
import { useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated'
import { scheduleOnRN } from 'react-native-worklets'
import { SETTLE_SPRING } from '../../components/motion/sheet-motion-values'
import { useReduceMotion } from '../../platform/accessibility/use-reduced-motion'
import { HOME_EASE_OUT } from './home-tabs'

export const DOCK_HEIGHT = 56
export const DOCK_PADDING = (DOCK_HEIGHT - 44) / 2

// The hit region includes the glass rim. The moving pill stays inside the padded track.
export function tabPosition(x: number, y: number, step: number, count: number): number {
  'worklet'
  if (step <= 0 || x < 0 || x > step * count + 2 * DOCK_PADDING || y < 0 || y > DOCK_HEIGHT) {
    return -1
  }
  return Math.max(0, Math.min(count - 1, (x - DOCK_PADDING) / step - 0.5))
}

export function useHomeTabScrub(index: number, count: number, select: (index: number) => void) {
  const reduced = useReduceMotion()
  const step = useSharedValue(0)
  const position = useSharedValue(index)
  const preview = useSharedValue(-1)
  const lift = useSharedValue(0)
  useEffect(() => {
    position.set(reduced ? index : withSpring(index, SETTLE_SPRING))
  }, [index, position, reduced])

  const gesture = useMemo(() => {
    const track = (event: { x: number; y: number }) => {
      'worklet'
      const value = tabPosition(event.x, event.y, step.get(), count)
      const next = Math.round(value)
      if (!reduced && next < 0 !== preview.get() < 0) {
        lift.set(withTiming(next < 0 ? 0 : 1, { duration: 120, easing: HOME_EASE_OUT }))
      }
      preview.set(next)
      position.set(value < 0 ? index : value)
    }
    return Gesture.Pan()
      .activeOffsetX([-4, 4])
      .failOffsetY([-12, 12])
      .maxPointers(1)
      .shouldCancelWhenOutside(true)
      .onStart(track)
      .onUpdate(track)
      .onEnd((event, success) => {
        'worklet'
        const target = success ? Math.round(tabPosition(event.x, event.y, step.get(), count)) : -1
        preview.set(-1)
        lift.set(reduced ? 0 : withSpring(0, { duration: 400, dampingRatio: 0.8 }))
        const destination = target < 0 ? index : target
        position.set(reduced ? destination : withSpring(destination, SETTLE_SPRING))
        if (target >= 0) {
          scheduleOnRN(select, target)
        }
      })
  }, [count, index, lift, position, preview, reduced, select, step])
  const motion = useAnimatedStyle(() => {
    const value = position.get()
    const stretch = reduced ? 0 : Math.abs(Math.sin(value * Math.PI)) * 0.045
    const raised = reduced ? 0 : lift.get()
    return {
      transform: [
        { translateX: value * step.get() },
        { scaleX: 1 + stretch + raised * 0.14 },
        { scaleY: 1 - stretch / 2 + raised * 0.09 }
      ]
    }
  }, [position, step, reduced, lift])
  return { gesture, motion, position, preview, step }
}
