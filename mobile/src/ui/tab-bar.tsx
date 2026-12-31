import { StyleSheet, View } from 'react-native'
import { Gesture, GestureDetector } from 'react-native-gesture-handler'
import Animated, {
  interpolate,
  useAnimatedStyle,
  useReducedMotion,
  useSharedValue,
  withSpring,
  withTiming,
  type SharedValue
} from 'react-native-reanimated'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { scheduleOnRN } from 'react-native-worklets'
import { faint, useStyles, useTheme, type Theme } from '../theme'
import { TABS } from './drawings'
import { Drawing } from './icon'
import { GLIDE } from './motion'

const WIDTH = 228
const PAD = 6
const EACH = (WIDTH - 2 * PAD) / TABS.length
const LINE =
  'fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"'
const FULL = 'fill="currentColor" fill-rule="evenodd"'

/** Goes to a tab. `over` says that the one between is only passed, and isn't to be seen. */
export function glide(at: SharedValue<number>, over: SharedValue<boolean>, to: number, still: boolean): void {
  'worklet'
  over.value = Math.abs(to - at.value) > 1.5
  at.value = still ? to : withSpring(to, GLIDE)
}

function Tab({ at, index, news }: { at: SharedValue<number>; index: number; news: boolean }) {
  const theme = useTheme()
  const on = useAnimatedStyle(() => ({ opacity: 1 - Math.min(1, Math.abs(at.value - index)) }))
  const off = useAnimatedStyle(() => ({ opacity: Math.min(1, Math.abs(at.value - index)) }))
  return (
    <View style={styles.tab}>
      <Animated.View style={off}>
        <Drawing inside={TABS[index]!.line} size={24} color={theme.textMuted} attributes={LINE} />
      </Animated.View>
      <Animated.View style={[styles.over, on]}>
        <Drawing inside={TABS[index]!.full} size={24} color={theme.textPrimary} attributes={FULL} />
      </Animated.View>
      {news && <View style={[styles.news, { backgroundColor: theme.actionText }]} />}
    </View>
  )
}

/** One sheet of glass, lit from above. The icon alone tells the tab; what slides under it shows
 * only while a finger drags. `at` is the tab that is shown, and between two on the way. */
export function TabBar({
  at,
  over,
  labels,
  news,
  tab,
  onPick
}: {
  at: SharedValue<number>
  over: SharedValue<boolean>
  labels: string[]
  /** What is new behind each, which a dot tells of. */
  news: (string | undefined)[]
  tab: number
  onPick: (tab: number) => void
}) {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  const still = useReducedMotion()
  const dragged = useSharedValue(0)

  const place = (x: number): number => {
    'worklet'
    return Math.min(TABS.length - 1, Math.max(0, (x - PAD) / EACH - 0.5))
  }
  const settle = (to: number): void => {
    'worklet'
    glide(at, over, to, still)
    scheduleOnRN(onPick, to)
  }
  const pan = Gesture.Pan()
    .minDistance(6)
    .onStart(() => {
      over.value = false
      dragged.value = withTiming(1, { duration: 140 })
    })
    .onUpdate((event) => {
      at.value = place(event.x)
    })
    .onEnd((event) => settle(Math.round(place(event.x))))
    .onFinalize(() => {
      dragged.value = withTiming(0, { duration: 180 })
    })
  const tap = Gesture.Tap().onEnd((event) => settle(Math.round(place(event.x))))

  const under = useAnimatedStyle(() => ({
    opacity: dragged.value,
    transform: [{ translateX: at.value * EACH }, { scale: interpolate(dragged.value, [0, 1], [0.9, 1]) }]
  }))
  return (
    <GestureDetector gesture={Gesture.Race(pan, tap)}>
      <View style={[s.bar, { bottom: Math.max(18, insets.bottom + 6) }]} accessibilityRole="tablist">
        <Animated.View style={[s.under, under]} />
        {labels.map((label, index) => (
          <View
            key={label}
            accessible
            accessibilityRole="tab"
            accessibilityLabel={news[index] ? `${label}, ${news[index]}` : label}
            accessibilityState={{ selected: index === tab }}
            onAccessibilityTap={() => {
              glide(at, over, index, true)
              onPick(index)
            }}
          >
            <Tab at={at} index={index} news={!!news[index]} />
          </View>
        ))}
      </View>
    </GestureDetector>
  )
}

const styles = StyleSheet.create({
  tab: { width: EACH, height: 44, alignItems: 'center', justifyContent: 'center' },
  over: { position: 'absolute' },
  news: { position: 'absolute', top: 9, left: EACH / 2 + 9, width: 7, height: 7, borderRadius: 3.5 }
})

const make = (t: Theme) =>
  StyleSheet.create({
    bar: {
      position: 'absolute',
      alignSelf: 'center',
      flexDirection: 'row',
      width: WIDTH,
      padding: PAD,
      borderRadius: 28,
      backgroundColor: faint(t.bgPanel, 0.94),
      borderWidth: StyleSheet.hairlineWidth,
      borderColor: t.glassRim,
      borderTopColor: t.isDark ? '#dce8ff38' : '#ffffff',
      boxShadow: t.isDark
        ? '0 10px 30px -6px #0000008c, 0 2px 6px -2px #0000008c'
        : '0 10px 30px -6px #1b2a4a2e, 0 2px 6px -2px #1b2a4a2e'
    },
    under: {
      position: 'absolute',
      left: PAD,
      top: PAD,
      width: EACH,
      height: 44,
      borderRadius: 22,
      backgroundColor: faint(t.textPrimary, 0.08)
    }
  })
