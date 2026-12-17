import { useEffect, useMemo } from 'react'

/**
 * Smooth bottom-follow glide for streaming transcript growth.
 * Yields immediately when the user interacts (wheel/pointer/touch) or when cancelled.
 */
const MAX_GLIDE_DISTANCE_PX = 360
const GLIDE_SNAP_THRESHOLD_PX = 1.5
const GLIDE_EASE_FACTOR = 0.28

const GLIDE_MIN_ADVANCE_PX = 0.25

function shouldReduceMotion(): boolean {
  if (
    typeof document !== 'undefined' &&
    document.documentElement.hasAttribute('data-reduce-effects')
  ) {
    return true
  }
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  )
}

export type SmoothBottomGlide = {
  glideToEnd: (element: HTMLElement) => void
  cancel: () => void
}

export function createSmoothBottomGlide(
  onStep: (element: HTMLElement, top: number) => void,
  onSnapEnd: () => void
): SmoothBottomGlide {
  let frameId: number | null = null

  const cancel = (): void => {
    if (frameId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(frameId)
      frameId = null
    }
  }

  const glideToEnd = (element: HTMLElement): void => {
    const target = Math.max(0, element.scrollHeight - element.clientHeight)
    const remaining = target - element.scrollTop
    if (
      typeof requestAnimationFrame !== 'function' ||
      shouldReduceMotion() ||
      remaining <= GLIDE_SNAP_THRESHOLD_PX ||
      remaining > MAX_GLIDE_DISTANCE_PX
    ) {
      cancel()
      onSnapEnd()
      return
    }
    if (frameId !== null) {
      return
    }
    const tick = (): void => {
      frameId = null
      if (!element.isConnected || shouldReduceMotion()) {
        onSnapEnd()
        return
      }
      const beforeTop = element.scrollTop
      const nextTarget = Math.max(0, element.scrollHeight - element.clientHeight)
      const delta = nextTarget - beforeTop
      if (delta <= GLIDE_SNAP_THRESHOLD_PX) {
        onSnapEnd()
        return
      }
      onStep(element, beforeTop + Math.max(1, delta * GLIDE_EASE_FACTOR))
      // Stop spinning when fractional DPR/zoom clamping prevents scrollTop from advancing.
      if (element.scrollTop - beforeTop < GLIDE_MIN_ADVANCE_PX) {
        onSnapEnd()
        return
      }
      frameId = requestAnimationFrame(tick)
    }
    frameId = requestAnimationFrame(tick)
  }

  return { glideToEnd, cancel }
}

export function useSmoothBottomGlide(
  performApplicationScroll: (apply: () => void) => void,
  scrollToEnd: () => void
): SmoothBottomGlide {
  const glide = useMemo(
    () =>
      createSmoothBottomGlide(
        (el, top) =>
          performApplicationScroll(() => {
            el.scrollTop = top
          }),
        () => performApplicationScroll(scrollToEnd)
      ),
    [performApplicationScroll, scrollToEnd]
  )
  useEffect(() => () => glide.cancel(), [glide])
  return glide
}
