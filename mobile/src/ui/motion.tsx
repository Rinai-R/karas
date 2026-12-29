import { useEffect, useState, type ReactNode } from 'react'
import { StyleSheet, View } from 'react-native'
import Animated, {
  Easing,
  cancelAnimation,
  useAnimatedStyle,
  useReducedMotion,
  useSharedValue,
  withRepeat,
  withTiming
} from 'react-native-reanimated'
import type { StyleProp, ViewStyle } from 'react-native'
import { scheduleOnRN } from 'react-native-worklets'
import { useTheme } from '../theme'
import { Icon } from './icon'

/** For what slides into place, such as sheets and the tab bar. No bounce. */
export const GLIDE = { damping: 32, stiffness: 320, mass: 0.9, overshootClamping: true }
export const EASE = Easing.bezier(0.22, 0.8, 0.28, 1)

/** Comes into view where it is, from a little below, or growing. Reanimated's own entering
 * animations can leave a view invisible when the phone asks for less motion. */
export function Appear({
  from = 'here',
  style,
  children
}: {
  from?: 'here' | 'below' | 'small'
  style?: StyleProp<ViewStyle>
  children: ReactNode
}) {
  const still = useReducedMotion()
  const shown = useSharedValue(still ? 1 : 0)
  useEffect(() => {
    shown.value = still ? 1 : withTiming(1, { duration: 220, easing: EASE })
  }, [shown, still])
  const moving = useAnimatedStyle(() => ({
    opacity: shown.value,
    transform: [
      { translateY: from === 'below' ? (1 - shown.value) * 14 : 0 },
      { scale: from === 'small' ? 0.6 + shown.value * 0.4 : 1 }
    ]
  }))
  return <Animated.View style={[style, moving]}>{children}</Animated.View>
}

/** What it holds unfolds from under what is above it, and is gone once it is folded. */
export function Fold({ open, children }: { open: boolean; children: ReactNode }) {
  const still = useReducedMotion()
  const [there, setThere] = useState(open)
  // Open from the start, it is in the flow until its height is known, so that nothing jumps.
  const [flows, setFlows] = useState(open)
  const [measured, setMeasured] = useState(false)
  const height = useSharedValue(0)
  const shown = useSharedValue(open ? 1 : 0)
  if (open && !there) {
    setThere(true)
  }

  useEffect(() => {
    if (!measured) {
      return
    }
    const to = open ? 1 : 0
    const done = (finished?: boolean): void => {
      'worklet'
      if (finished && !to) {
        scheduleOnRN(setThere, false)
      }
    }
    shown.value = withTiming(to, { duration: still ? 0 : 240, easing: EASE }, done)
  }, [open, measured, shown, still])
  useEffect(() => {
    if (measured && flows) {
      const timer = setTimeout(() => setFlows(false), 50)
      return () => clearTimeout(timer)
    }
  }, [measured, flows])

  const style = useAnimatedStyle(() => ({
    height: height.value ? height.value * shown.value : 'auto',
    opacity: shown.value
  }))
  if (!there) {
    return null
  }
  return (
    <Animated.View style={[styles.fold, style]}>
      <View
        style={flows ? undefined : styles.measured}
        onLayout={(event) => {
          height.value = event.nativeEvent.layout.height
          setMeasured(true)
        }}
      >
        {children}
      </View>
    </Animated.View>
  )
}

/** Turns with what it belongs to: down while that is open, to the right while it isn't. */
export function Chevron({ open, size = 16, color }: { open: boolean; size?: number; color?: string }) {
  const theme = useTheme()
  const still = useReducedMotion()
  const turn = useSharedValue(open ? 0 : -90)
  useEffect(() => {
    turn.value = withTiming(open ? 0 : -90, { duration: still ? 0 : 220, easing: EASE })
  }, [open, turn, still])
  const style = useAnimatedStyle(() => ({ transform: [{ rotate: `${turn.value}deg` }] }))
  return (
    <Animated.View style={style}>
      <Icon name="ChevronDown" size={size} color={color ?? theme.textMuted} />
    </Animated.View>
  )
}

/** Fades and comes back for as long as it is there. */
export function Pulse({ children }: { children: ReactNode }) {
  const still = useReducedMotion()
  const shown = useSharedValue(1)
  useEffect(() => {
    if (!still) {
      shown.value = withRepeat(withTiming(0.35, { duration: 700, easing: Easing.inOut(Easing.quad) }), -1, true)
    }
    return () => cancelAnimation(shown)
  }, [shown, still])
  const style = useAnimatedStyle(() => ({ opacity: shown.value }))
  return <Animated.View style={style}>{children}</Animated.View>
}

export function Spinner({ size = 16 }: { size?: number }) {
  const theme = useTheme()
  const still = useReducedMotion()
  const turn = useSharedValue(0)
  useEffect(() => {
    if (!still) {
      turn.value = withRepeat(withTiming(360, { duration: 1100, easing: Easing.linear }), -1)
    }
    return () => cancelAnimation(turn)
  }, [turn, still])
  const style = useAnimatedStyle(() => ({ transform: [{ rotate: `${turn.value}deg` }] }))
  return (
    <Animated.View style={style}>
      <Icon name="LoaderCircle" size={size} color={theme.agentWorking} />
    </Animated.View>
  )
}

const styles = StyleSheet.create({
  fold: { overflow: 'hidden' },
  measured: { position: 'absolute', left: 0, right: 0, top: 0 }
})
