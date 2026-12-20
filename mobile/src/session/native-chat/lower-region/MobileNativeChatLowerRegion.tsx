import { useEffect, type ReactNode } from 'react'
import { Keyboard, Platform } from 'react-native'
import { useReduceMotion } from '../../../platform/accessibility/use-reduced-motion'

export function MobileNativeChatLowerRegion({
  children
}: {
  children: ReactNode
  composerPresent?: boolean
  scopeKey?: string
}) {
  const reduced = useReduceMotion()
  // iOS reports the frame before the inset commits. Android already reports the measured position.
  useEffect(() => {
    if (Platform.OS !== 'ios' || reduced) {
      return
    }
    const subscription = Keyboard.addListener('keyboardWillChangeFrame', (frame) => {
      Keyboard.scheduleLayoutAnimation(frame)
    })
    return () => subscription.remove()
  }, [reduced])
  return children
}
