// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createSmoothBottomGlide } from './native-chat-smooth-glide'

afterEach(() => {
  delete document.documentElement.dataset.reduceEffects
  vi.unstubAllGlobals()
})

describe('createSmoothBottomGlide', () => {
  it('snaps immediately without scheduling rAF when data-reduce-effects is set', () => {
    document.documentElement.dataset.reduceEffects = ''
    const raf = vi.fn(() => 1)
    vi.stubGlobal('requestAnimationFrame', raf)

    const el = document.createElement('div')
    Object.defineProperties(el, {
      scrollTop: { value: 100, writable: true, configurable: true },
      scrollHeight: { value: 700, configurable: true },
      clientHeight: { value: 500, configurable: true }
    })

    const onStep = vi.fn()
    const onSnapEnd = vi.fn()
    const glide = createSmoothBottomGlide(onStep, onSnapEnd)
    glide.glideToEnd(el)

    expect(raf).not.toHaveBeenCalled()
    expect(onStep).not.toHaveBeenCalled()
    expect(onSnapEnd).toHaveBeenCalledOnce()
  })

  it('stops spinning if scrollTop clamps and fails to advance', () => {
    const callbacks: FrameRequestCallback[] = []
    let nextId = 1
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      callbacks.push(cb)
      return nextId++
    })
    vi.stubGlobal('cancelAnimationFrame', vi.fn())

    const el = document.createElement('div')
    document.body.appendChild(el)
    // Simulate fractional DPR clamp: scrollHeight - clientHeight = 200, but scrollTop clamps at 198 (> 1.5px short)
    let clampedTop = 198
    Object.defineProperties(el, {
      scrollTop: {
        get: () => clampedTop,
        set: (v: number) => {
          clampedTop = Math.min(198, v)
        },
        configurable: true
      },
      scrollHeight: { value: 700, configurable: true },
      clientHeight: { value: 500, configurable: true }
    })

    const onStep = vi.fn((target: HTMLElement, top: number) => {
      target.scrollTop = top
    })
    const onSnapEnd = vi.fn()
    const glide = createSmoothBottomGlide(onStep, onSnapEnd)
    glide.glideToEnd(el)

    expect(callbacks).toHaveLength(1)
    callbacks.shift()?.(16)

    // Must not schedule another frame after failing to make progress
    expect(callbacks).toHaveLength(0)
    expect(onSnapEnd).toHaveBeenCalledOnce()
    el.remove()
  })
})
