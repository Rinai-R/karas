import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react'
import { StyleSheet, View } from 'react-native'
import Animated, { useAnimatedStyle, useReducedMotion, useSharedValue, withTiming } from 'react-native-reanimated'
import { firstOf, mend, onward, settledTo, type Pace } from '../desk/pace'
import { Markdown } from './markdown'
import { EASE, Fold } from './motion'

const EVERY_MS = 45
/** Once nothing more came for this long, the text is taken to be complete. */
const QUIET_MS = 900

/** How much of each text was shown, so that one that scrolled away and back doesn't start over. */
const paces = new Map<string, Pace>()

/** The texts that are being let out right now, by their ids. */
const writing = new Set<string>()
const listeners = new Set<() => void>()

function listen(on: () => void): () => void {
  listeners.add(on)
  return () => listeners.delete(on)
}

/** Whether any text of a session is still being let out, though all of it may have arrived. */
export const useWriting = (session: string): boolean =>
  useSyncExternalStore(listen, () => [...writing].some((id) => id.startsWith(`${session}/`)))

/** Gets as high as what is in it, smoothly, and so what is above moves up smoothly, too. */
function Growing({ children }: { children: ReactNode }) {
  // Until its height is known it is in the flow, so that nothing jumps.
  const [flows, setFlows] = useState(true)
  const height = useSharedValue(-1)
  useEffect(() => {
    const timer = setTimeout(() => setFlows(false), 60)
    return () => clearTimeout(timer)
  }, [])
  const style = useAnimatedStyle(() => (height.value < 0 ? {} : { height: height.value }))
  return (
    <Animated.View style={[styles.growing, style]}>
      <View
        style={!flows && styles.inside}
        onLayout={(event) => {
          const to = event.nativeEvent.layout.height
          height.value = height.value < 0 ? to : withTiming(to, { duration: 180, easing: EASE })
        }}
      >
        {children}
      </View>
    </Animated.View>
  )
}

/** Markdown that may still be written: what is new comes in evenly. It starts with nothing if it is
 * `fresh`. `foot` follows once all of it is there. */
export function Written({ id, text, fresh, foot }: { id: string; text: string; fresh: boolean; foot?: ReactNode }) {
  const still = useReducedMotion()
  const there = text.length
  const [pace, setPace] = useState<Pace>(() => paces.get(id) ?? { shown: fresh ? 0 : there, speed: 0 })
  const now = useRef(pace)
  const goal = useRef(there)
  const waits = !still && pace.shown < there
  // It stays what it is once it grew: drawn in another way it would jump.
  const [grew, setGrew] = useState(waits)
  if (waits && !grew) {
    setGrew(true)
  }
  const [complete, setComplete] = useState(!waits)
  if (waits && complete) {
    setComplete(false)
  }
  useEffect(() => {
    goal.current = there
  }, [there])
  useEffect(() => {
    if (!waits) {
      const timer = setTimeout(() => setComplete(true), QUIET_MS)
      return () => clearTimeout(timer)
    }
    let last = Date.now()
    const timer = setInterval(() => {
      const at = Date.now()
      // After a while in the background it doesn't jump.
      now.current = onward(now.current, goal.current, Math.min(at - last, 200) / 1000)
      last = at
      paces.set(id, now.current)
      setPace(now.current)
    }, EVERY_MS)
    return () => clearInterval(timer)
  }, [waits, id])
  useEffect(() => {
    if (!waits) {
      return
    }
    writing.add(id)
    listeners.forEach((listen) => listen())
    return () => {
      writing.delete(id)
      listeners.forEach((listen) => listen())
    }
  }, [waits, id])

  if (!grew || still) {
    return (
      <>
        <Markdown text={text} />
        {foot}
      </>
    )
  }
  const shown = waits ? firstOf(text, pace.shown) : text
  const at = settledTo(shown)
  const rest = shown.slice(at)
  return (
    <>
      <Growing>
        {at > 0 && <Markdown text={shown.slice(0, at)} />}
        <Markdown text={complete ? rest : mend(rest)} />
      </Growing>
      <Fold open={!waits && !!foot}>{foot}</Fold>
    </>
  )
}

const styles = StyleSheet.create({
  growing: { overflow: 'hidden' },
  inside: { position: 'absolute', left: 0, right: 0, top: 0 }
})
