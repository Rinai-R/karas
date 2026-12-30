import type { ReactNode } from 'react'
import { ScrollView, StyleSheet, Text, View } from 'react-native'
import { useReanimatedKeyboardAnimation } from 'react-native-keyboard-controller'
import Animated, { useAnimatedStyle } from 'react-native-reanimated'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { tr } from '../i18n'
import { nav } from '../nav'
import { useStyles, type Theme } from '../theme'
import { Backdrop, GlassButton } from './basics'

export function Back() {
  return <GlassButton icon="ChevronLeft" label={tr('Back', '返回上一级')} onPress={() => nav.goBack()} />
}

/** The bar on top: something at its start, a name in the middle, and something at its end. */
export function Bar({ start, children, end }: { start?: ReactNode; children?: ReactNode; end?: ReactNode }) {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  return (
    <View style={[s.bar, { paddingTop: insets.top + 8 }]}>
      <View style={s.side}>{start}</View>
      <View style={s.middle}>{children}</View>
      <View style={s.side}>{end}</View>
    </View>
  )
}

/** The rest of a page, as far as the keyboard leaves it. */
function Rest({ children }: { children: ReactNode }) {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  const keyboard = useReanimatedKeyboardAnimation()
  const lift = useAnimatedStyle(() => ({
    // Its height is below zero.
    paddingBottom: Math.max(-keyboard.height.value, insets.bottom) + 16
  }))
  return <Animated.View style={[s.content, s.rest, lift]}>{children}</Animated.View>
}

/** A page behind a name, with a way back. With `fill` it doesn't scroll, and what is on it shares the
 * height that is left. */
export function Page({
  title,
  end,
  fill,
  children
}: {
  title?: string
  end?: ReactNode
  fill?: boolean
  children: ReactNode
}) {
  const s = useStyles(make)
  const insets = useSafeAreaInsets()
  return (
    <View style={s.page}>
      <Backdrop />
      <Bar start={<Back />} end={end}>
        {!!title && (
          <Text style={s.title} numberOfLines={1}>
            {title}
          </Text>
        )}
      </Bar>
      {fill ? (
        <Rest>{children}</Rest>
      ) : (
        <ScrollView
          contentContainerStyle={[s.content, { paddingBottom: insets.bottom + 32 }]}
          keyboardShouldPersistTaps="handled"
          showsVerticalScrollIndicator={false}
        >
          {children}
        </ScrollView>
      )}
    </View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    page: { flex: 1 },
    bar: { flexDirection: 'row', alignItems: 'center', gap: 8, paddingHorizontal: 16, paddingBottom: 8 },
    side: { minWidth: 44 },
    middle: { flex: 1, minWidth: 0, alignItems: 'center' },
    title: { fontSize: 17, lineHeight: 22, fontWeight: '600', color: t.textPrimary },
    content: { paddingHorizontal: 16 },
    rest: { flex: 1 }
  })
