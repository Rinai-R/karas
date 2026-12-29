import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { BackHandler, Keyboard, ScrollView, StyleSheet, Text, View } from 'react-native'
import { Gesture, GestureDetector } from 'react-native-gesture-handler'
import { useReanimatedKeyboardAnimation } from 'react-native-keyboard-controller'
import Animated, {
  useAnimatedStyle,
  useReducedMotion,
  useSharedValue,
  withSpring,
  withTiming
} from 'react-native-reanimated'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { scheduleOnRN } from 'react-native-worklets'
import { tr } from '../i18n'
import { useStyles, useTheme, type Theme } from '../theme'
import { Press } from './basics'
import { Icon } from './icon'
import { Appear, EASE, GLIDE } from './motion'

type Shown = { title: string; body: ReactNode; id: number }

let show: (sheet: { title: string; body: ReactNode } | undefined) => void = () => {}
let tell: (text: string) => void = () => {}

/** Slides a sheet over the page. One that is there makes way for it. */
export function openSheet(title: string, body: ReactNode): void {
  Keyboard.dismiss()
  show({ title, body })
}

export function closeSheet(): void {
  show(undefined)
}

/** Says something in passing. */
export function toast(text: string): void {
  tell(text)
}

export function said(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error)
  return text === 'the computer is gone' ? tr('The computer is not connected', '电脑没有连上') : text
}

function Sheet({ sheet, leaving, onGone }: { sheet: Shown; leaving: boolean; onGone: () => void }) {
  const s = useStyles(make)
  const theme = useTheme()
  const insets = useSafeAreaInsets()
  const still = useReducedMotion()
  const keyboard = useReanimatedKeyboardAnimation()
  // From 1, below the screen, to 0.
  const away = useSharedValue(1)
  const height = useSharedValue(600)
  const drag = useSharedValue(0)

  useEffect(() => {
    if (leaving) {
      away.value = withTiming(1, { duration: still ? 0 : 200, easing: EASE }, () => {
        scheduleOnRN(onGone)
      })
    } else {
      away.value = still ? 0 : withSpring(0, GLIDE)
    }
  }, [leaving, away, still, onGone])

  const pan = Gesture.Pan()
    .activeOffsetY(8)
    .failOffsetY(-8)
    .onUpdate((event) => {
      drag.value = Math.max(0, event.translationY)
    })
    .onEnd((event) => {
      if (drag.value > height.value * 0.3 || event.velocityY > 900) {
        scheduleOnRN(closeSheet)
      } else {
        drag.value = withSpring(0, GLIDE)
      }
    })

  const shade = useAnimatedStyle(() => ({
    opacity: (1 - away.value) * (1 - Math.min(1, drag.value / height.value) * 0.8)
  }))
  const card = useAnimatedStyle(() => ({
    // The keyboard's height is below zero.
    bottom: Math.max(-keyboard.height.value, insets.bottom) + 10,
    transform: [{ translateY: away.value * (height.value + insets.bottom + 24) + drag.value }]
  }))
  return (
    <View style={StyleSheet.absoluteFill} pointerEvents={leaving ? 'none' : 'auto'}>
      <Animated.View style={[StyleSheet.absoluteFill, s.shade, shade]}>
        <Press
          style={StyleSheet.absoluteFill}
          onPress={closeSheet}
          accessibilityLabel={tr('Close', '关闭')}
        />
      </Animated.View>
      <Animated.View
        style={[s.sheet, card]}
        onLayout={(event) => {
          height.value = event.nativeEvent.layout.height
        }}
        accessibilityViewIsModal
      >
        <GestureDetector gesture={pan}>
          <View style={s.head}>
            <Text style={s.title} numberOfLines={1}>
              {sheet.title}
            </Text>
            <Press style={s.close} onPress={closeSheet} accessibilityLabel={tr('Close', '关闭')}>
              <Icon name="X" size={20} color={theme.textSecondary} />
            </Press>
          </View>
        </GestureDetector>
        <ScrollView
          style={s.scroll}
          contentContainerStyle={s.body}
          keyboardShouldPersistTaps="handled"
          showsVerticalScrollIndicator={false}
        >
          {sheet.body}
        </ScrollView>
      </Animated.View>
    </View>
  )
}

/** Holds what lies over all pages: the open sheet, and what is said in passing. */
export function Overlays() {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  const [sheet, setSheet] = useState<Shown>()
  const [leaving, setLeaving] = useState(false)
  const [text, setText] = useState('')
  const count = useRef(0)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)

  useEffect(() => {
    show = (next) => {
      if (next) {
        setLeaving(false)
        setSheet({ ...next, id: ++count.current })
      } else {
        Keyboard.dismiss()
        setLeaving(true)
      }
    }
    tell = (next) => {
      clearTimeout(timer.current)
      setText(next)
      timer.current = setTimeout(() => setText(''), 2400)
    }
  }, [])

  const open = !!sheet && !leaving
  useEffect(() => {
    if (!open) {
      return
    }
    const back = BackHandler.addEventListener('hardwareBackPress', () => {
      closeSheet()
      return true
    })
    return () => back.remove()
  }, [open])

  const gone = useCallback(() => {
    setSheet(undefined)
    setLeaving(false)
  }, [])
  return (
    <>
      {sheet && <Sheet key={sheet.id} sheet={sheet} leaving={leaving} onGone={gone} />}
      {!!text && (
        <View
          style={[s.toast, { bottom: insets.bottom + 92 }]}
          pointerEvents="none"
          accessibilityLiveRegion="polite"
        >
          <Appear key={text} from="below" style={s.toastBody}>
            <Text style={s.toastText}>{text}</Text>
          </Appear>
        </View>
      )}
    </>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    shade: { backgroundColor: '#03071066' },
    sheet: {
      position: 'absolute',
      left: 10,
      right: 10,
      maxHeight: '80%',
      borderRadius: 24,
      backgroundColor: t.sheetSurface,
      borderWidth: 1,
      borderColor: t.glassRim,
      overflow: 'hidden'
    },
    head: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 8,
      paddingLeft: 20,
      paddingRight: 10,
      paddingTop: 10,
      paddingBottom: 6
    },
    title: { flex: 1, fontSize: 16, lineHeight: 21, fontWeight: '600', color: t.textPrimary },
    close: {
      width: 44,
      height: 44,
      borderRadius: 22,
      alignItems: 'center',
      justifyContent: 'center'
    },
    scroll: { flexGrow: 0 },
    body: { paddingHorizontal: 12, paddingBottom: 16 },
    toast: { position: 'absolute', alignSelf: 'center', maxWidth: '86%' },
    toastBody: {
      paddingHorizontal: 16,
      paddingVertical: 10,
      borderRadius: 22,
      backgroundColor: t.surfaceBright
    },
    toastText: { fontSize: 14, lineHeight: 19, color: t.onCreateActionFill, textAlign: 'center' }
  })
