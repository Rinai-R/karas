import { useEffect, useRef, useState } from 'react'

/** A call that settles sooner never shows a running state; matches the activity loading-label delay. */
export const NATIVE_CHAT_RUNNING_CHROME_DELAY_MS = 180
/** A running state that did show stays this long, so it reads as a state rather than a flicker. */
export const NATIVE_CHAT_RUNNING_CHROME_MIN_MS = 300

type Phase = 'quiet' | 'shown' | 'finished' | 'settled'

/** What a tool row draws for its run: `running` is the held, visible running state; `justFinished`
 *  marks a row whose running state was seen and has now ended, so its check may draw itself. */
export function useNativeChatRunningChrome(isRunning: boolean): {
  running: boolean
  justFinished: boolean
} {
  const [phase, setPhase] = useState<Phase>(isRunning ? 'quiet' : 'settled')
  const shownAt = useRef(0)
  useEffect(() => {
    if (phase === 'quiet' && isRunning) {
      const timer = setTimeout(() => {
        shownAt.current = performance.now()
        setPhase('shown')
      }, NATIVE_CHAT_RUNNING_CHROME_DELAY_MS)
      return () => clearTimeout(timer)
    }
    if (phase === 'shown' && !isRunning) {
      const left = NATIVE_CHAT_RUNNING_CHROME_MIN_MS - (performance.now() - shownAt.current)
      const timer = setTimeout(() => setPhase('finished'), Math.max(0, left))
      return () => clearTimeout(timer)
    }
    return undefined
  }, [isRunning, phase])
  return { running: phase === 'shown', justFinished: phase === 'finished' }
}
