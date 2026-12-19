import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { expect, it, vi } from 'vitest'
import { useKeyboardPersistingTaps } from './keyboard-persisting-taps'

function Controls() {
  const keepFocus = useKeyboardPersistingTaps('handled')
  return <div ref={keepFocus} />
}

it('leaves native composer taps to the OS even when Hermes exposes HTMLElement', () => {
  class NativeView {
    addEventListener = vi.fn()
    removeEventListener = vi.fn()
  }
  const view = new NativeView()
  vi.stubGlobal('HTMLElement', NativeView)
  let tree: ReactTestRenderer | undefined
  try {
    act(() => {
      tree = create(<Controls />, { createNodeMock: () => view })
    })
    expect(view.addEventListener).not.toHaveBeenCalled()
  } finally {
    act(() => tree?.unmount())
    vi.unstubAllGlobals()
  }
})
