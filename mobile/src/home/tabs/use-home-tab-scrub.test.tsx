import { useLayoutEffect } from 'react'
import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { expect, it, onTestFinished, vi } from 'vitest'
import { tabPosition, useHomeTabScrub } from './use-home-tab-scrub'

let reduced = false
vi.mock('../../platform/accessibility/use-reduced-motion', () => ({
  useReduceMotion: () => reduced
}))
vi.mock('./home-tabs', () => ({ HOME_EASE_OUT: (n: number) => n }))
vi.mock('react-native-worklets', () => ({
  scheduleOnRN: (fn: (n: number) => void, n: number) => fn(n)
}))
let style: () => { transform: [{ translateX: number }, { scaleX: number }] }
vi.mock('react-native-reanimated', () => ({
  useSharedValue: (n: number) => ({
    get: () => n,
    set: (value: number) => {
      n = value
    }
  }),
  useAnimatedStyle: (read: typeof style) => {
    style = read
    return {}
  },
  withSpring: (n: number) => n,
  withTiming: (n: number) => n
}))

type Point = { x: number; y: number }
let move: (e: Point) => void
let end: (e: Point, success: boolean) => void
vi.mock('react-native-gesture-handler', () => ({
  Gesture: {
    Pan: () => ({
      activeOffsetX() {
        return this
      },
      failOffsetY() {
        return this
      },
      shouldCancelWhenOutside() {
        return this
      },
      maxPointers() {
        return this
      },
      onStart() {
        return this
      },
      onUpdate(cb: typeof move) {
        move = cb
        return this
      },
      onEnd(cb: typeof end) {
        end = cb
        return this
      }
    })
  }
}))

function mount(reduce: boolean) {
  reduced = reduce
  const select = vi.fn()
  let preview!: { get: () => number }
  function Test() {
    const scrub = useHomeTabScrub(3, 4, select)
    useLayoutEffect(() => {
      preview = scrub.preview
      scrub.step.set(80)
    }, [scrub])
    return null
  }
  let tree!: ReactTestRenderer
  act(() => {
    tree = create(<Test />)
  })
  onTestFinished(() => {
    act(() => tree.unmount())
  })
  return { select, preview, style }
}

it.each([false, true])(
  'tracks without navigating and commits only the release target (reduced=%s)',
  (reduce) => {
    const { select, preview, style } = mount(reduce)
    move({ x: 46, y: 24 })
    expect(preview.get()).toBe(0)
    expect(style().transform[1].scaleX).toBeCloseTo(reduce ? 1 : 1.14)
    move({ x: 166, y: 24 })
    expect(style().transform[0].translateX).toBe(120)
    expect(select).not.toHaveBeenCalled()
    end({ x: 206, y: 24 }, true)
    expect(select.mock.calls).toEqual([[2]])
    expect(preview.get()).toBe(-1)
    expect(style().transform[0].translateX).toBe(160)
    expect(style().transform[1].scaleX).toBe(1)
  }
)

it.each([
  [46, 24, false],
  [46, -1, true],
  [46, 57, true],
  [-1, 10, true],
  [333, 24, true]
] as const)(
  'restores the active tab on cancellation or outside release (%i,%i,%s)',
  (x, y, success) => {
    const { select, style } = mount(false)
    move({ x: 46, y: 24 })
    end({ x, y }, success)
    expect(select).not.toHaveBeenCalled()
    expect(style().transform[0].translateX).toBe(240)
  }
)

it('uses measured tab widths and includes both edges without selecting before layout', () => {
  expect(tabPosition(0, 0, 0, 4)).toBe(-1)
  expect(tabPosition(0, 0, 70, 3)).toBe(0)
  expect(tabPosition(222, 56, 70, 3)).toBe(2)
  expect(Math.round(tabPosition(75, 20, 70, 3))).toBe(0)
  expect(Math.round(tabPosition(76, 20, 70, 3))).toBe(1)
})
