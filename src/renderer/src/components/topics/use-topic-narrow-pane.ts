import { useLayoutEffect, useState, type RefObject } from 'react'

/** Breakpoint matching Tailwind `@3xl` (48rem = 768px): below this width the overview opens as a drawer. */
export const TOPIC_NARROW_PANE_PX = 768

/** Tracks whether the Topic pane container is narrower than the inline-overview breakpoint. */
export function useTopicNarrowPane(ref: RefObject<HTMLElement | null>): boolean {
  const [narrow, setNarrow] = useState(false)

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) {
      return
    }
    const update = (width: number): void => {
      // Unmeasured test DOM (clientWidth === 0) defaults to wide unless a test sets a positive width.
      if (width > 0) {
        setNarrow(width < TOPIC_NARROW_PANE_PX)
      }
    }
    update(el.clientWidth)
    if (typeof ResizeObserver === 'undefined') {
      return
    }
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width ?? el.clientWidth
      update(width)
    })
    observer.observe(el)
    return () => observer.disconnect()
  }, [ref])

  return narrow
}
