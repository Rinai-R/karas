import { useImperativeHandle, useRef, useState, type ReactElement, type ReactNode, type RefObject } from 'react'
import { FlatList, StyleSheet, View, type NativeScrollEvent, type NativeSyntheticEvent } from 'react-native'
import { useReanimatedKeyboardAnimation } from 'react-native-keyboard-controller'
import Animated, { useAnimatedStyle } from 'react-native-reanimated'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { held, onward } from '../desk/reading'
import { tr } from '../i18n'
import { useStyles, useTheme, type Theme } from '../theme'
import { Fade, GlassButton } from './basics'
import { Appear } from './motion'

/** A page to talk on: what was said, which stays at its end unless one scrolls up, and below it
 * what one answers with, over the keyboard. */
export function Conversation<T>({
  bar,
  pinned,
  items,
  keyOf,
  draw,
  empty,
  tail,
  head,
  onOlder,
  toEnd,
  children
}: {
  bar: ReactNode
  pinned?: ReactNode
  items: T[]
  keyOf: (item: T) => string
  draw: (item: T) => ReactElement
  empty?: ReactElement
  /** Goes on below the last item. */
  tail?: ReactElement
  /** Stands above the first item. */
  head?: ReactElement
  onOlder?: () => void
  /** Gets what goes to the end, for whoever writes something to see it there. */
  toEnd?: RefObject<(() => void) | null>
  children: ReactNode
}) {
  const s = useStyles(make)
  const theme = useTheme()
  const insets = useSafeAreaInsets()
  const keyboard = useReanimatedKeyboardAnimation()
  const list = useRef<FlatList<T>>(null)
  const [away, setAway] = useState(false)
  // What was there when one went up to read.
  const [was, setWas] = useState<T[]>()
  const shown = was ? held(was, items, keyOf) : items
  // The newest comes first, as the list is upside down: what is new grows from its start.
  const newest = [...shown].reverse()
  const scrolled = (event: NativeSyntheticEvent<NativeScrollEvent>): void => {
    const { contentOffset, layoutMeasurement } = event.nativeEvent
    setAway(contentOffset.y > 260)
    const isFar = contentOffset.y > 1.5 * layoutMeasurement.height
    if (isFar !== !!was) {
      setWas(isFar ? items : onward(shown, items, keyOf))
    }
  }
  const goToEnd = (): void => {
    setWas(undefined)
    // Once what is new is there.
    requestAnimationFrame(() => list.current?.scrollToOffset({ offset: 0, animated: !was }))
  }
  useImperativeHandle(toEnd, () => goToEnd)
  const lift = useAnimatedStyle(() => ({
    // Its height is below zero.
    paddingBottom: Math.max(-keyboard.height.value, insets.bottom) + 8
  }))
  return (
    <Animated.View style={[s.page, lift]}>
      {bar}
      {pinned}
      <View style={s.grow}>
        {items.length ? (
          <FlatList
            ref={list}
            inverted
            data={newest}
            keyExtractor={keyOf}
            renderItem={({ item }) => draw(item)}
            ListHeaderComponent={tail}
            ListFooterComponent={head}
            contentContainerStyle={s.list}
            // Reading further up isn't moved by what comes in below.
            maintainVisibleContentPosition={{ minIndexForVisible: 0, autoscrollToTopThreshold: 80 }}
            onScroll={scrolled}
            // Android drops those in between, also the one where it comes to rest.
            scrollEventThrottle={16}
            onEndReached={onOlder}
            onEndReachedThreshold={0.6}
            keyboardDismissMode="interactive"
            keyboardShouldPersistTaps="handled"
            showsVerticalScrollIndicator={false}
            initialNumToRender={14}
            windowSize={9}
          />
        ) : (
          <View style={s.empty}>{empty}</View>
        )}
        <Fade top height={20} color={theme.chatCanvas} />
        <Fade height={20} color={theme.chatCanvas} />
        {away && (
          <Appear from="small" style={s.down}>
            <GlassButton
              icon="ArrowDown"
              label={tr('To the end', '回到最新')}
              onPress={goToEnd}
            />
          </Appear>
        )}
      </View>
      {children}
    </Animated.View>
  )
}

const make = (t: Theme) =>
  StyleSheet.create({
    page: { flex: 1, backgroundColor: t.chatCanvas },
    grow: { flex: 1 },
    list: { paddingHorizontal: 18, paddingTop: 12, paddingBottom: 18 },
    empty: { flex: 1, alignItems: 'center', justifyContent: 'center', padding: 32 },
    down: {
      position: 'absolute',
      right: 16,
      bottom: 10,
      borderRadius: 22,
      backgroundColor: t.bgPanel
    }
  })
