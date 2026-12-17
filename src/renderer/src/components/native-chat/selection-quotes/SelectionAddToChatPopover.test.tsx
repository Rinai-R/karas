// @vitest-environment happy-dom
import { act, cleanup, fireEvent, render } from '@testing-library/react'
import { useRef } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { SelectionAddToChatPopover, type QuotableSelection } from './SelectionAddToChatPopover'

vi.mock('@/lib/window-activity/use-window-active', () => ({
  onWindowActiveChange: () => () => {},
  readWindowActive: () => null
}))

vi.mock('@/lib/window-activity/viewport-size-change-listener', () => ({
  addViewportSizeChangeListener: () => () => {}
}))

vi.mock('@/store/use-app-store-keys', () => ({
  useAppStoreKey: () => 14
}))

afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.restoreAllMocks()
})

function setupSelectionPopover({
  canAdd = true,
  withSideChat = true
}: { canAdd?: boolean; withSideChat?: boolean } = {}) {
  const onAdd = vi.fn()
  const onSideChat = withSideChat ? vi.fn() : undefined
  const refs: {
    rootEl: HTMLDivElement | null
    selectedSpan: HTMLSpanElement | null
    outsideButton: HTMLDivElement | null
  } = { rootEl: null, selectedSpan: null, outsideButton: null }
  let selectionRect = new DOMRect(100, 100, 120, 20)

  const readQuotable = (root: HTMLElement): QuotableSelection | null => {
    const sel = window.getSelection()
    if (!sel || sel.isCollapsed || !refs.selectedSpan || !root.contains(refs.selectedSpan)) {
      return null
    }
    const range = sel.getRangeAt(0)
    range.getBoundingClientRect = () => selectionRect
    range.getClientRects = () => {
      const list = {
        0: selectionRect,
        length: 1,
        item: (i: number) => (i === 0 ? selectionRect : null),
        [Symbol.iterator]: function* () {
          yield selectionRect
        }
      }
      // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: happy-dom Range.getClientRects mock requires DOMRectList shape
      return list as unknown as DOMRectList
    }
    return {
      text: 'selected phrase',
      range,
      ...(canAdd ? {} : { canAdd: false })
    }
  }

  function Harness() {
    const rootRef = useRef<HTMLDivElement | null>(null)
    return (
      <div>
        <div
          ref={(n) => {
            refs.outsideButton = n
          }}
          data-testid="outside-custom-control"
        >
          Outside dropdown trigger
        </div>
        <div
          ref={(n) => {
            rootRef.current = n
            refs.rootEl = n
          }}
        >
          <span
            ref={(n) => {
              refs.selectedSpan = n
            }}
          >
            selected phrase
          </span>
        </div>
        <SelectionAddToChatPopover
          rootRef={rootRef}
          enabled
          readQuotable={readQuotable}
          onAdd={onAdd}
          onSideChat={onSideChat}
        />
      </div>
    )
  }

  const view = render(<Harness />)
  const { rootEl, selectedSpan, outsideButton } = refs
  if (!rootEl || !selectedSpan || !outsideButton) {
    throw new Error('harness elements missing')
  }

  // Create a live selection inside root and trigger mouseup to show the toolbar.
  const range = document.createRange()
  range.selectNodeContents(selectedSpan)
  const sel = window.getSelection()
  sel?.removeAllRanges()
  sel?.addRange(range)
  act(() => {
    document.dispatchEvent(new Event('selectionchange'))
    fireEvent.mouseUp(window, { button: 0 })
  })

  return {
    view,
    rootEl,
    selectedSpan,
    outsideButton,
    onAdd,
    onSideChat,
    setRect: (r: DOMRect) => {
      selectionRect = r
    }
  }
}

describe('SelectionAddToChatPopover', () => {
  it('only preserves activating mousedown inside the chat selection, never on outside controls', () => {
    vi.useFakeTimers()
    const { view, selectedSpan, outsideButton } = setupSelectionPopover()
    act(() => {
      vi.advanceTimersByTime(10)
    })
    expect(view.getByRole('toolbar', { hidden: true })).toBeTruthy()

    // Window loses focus, then receives activating click on an OUTSIDE non-button element.
    vi.spyOn(document, 'hasFocus').mockReturnValue(false)
    act(() => {
      window.dispatchEvent(new Event('blur'))
    })

    const outsidePointerDown = new MouseEvent('pointerdown', {
      bubbles: true,
      cancelable: true,
      button: 0,
      clientX: 10,
      clientY: 10
    })
    const outsideMouseDown = new MouseEvent('mousedown', {
      bubbles: true,
      cancelable: true,
      button: 0,
      clientX: 10,
      clientY: 10
    })
    act(() => {
      outsideButton.dispatchEvent(outsidePointerDown)
      outsideButton.dispatchEvent(outsideMouseDown)
    })

    // Outside click must NOT have mousedown prevented and must close the popover.
    expect(outsideMouseDown.defaultPrevented).toBe(false)
    expect(view.queryByRole('toolbar', { hidden: true })).toBeNull()

    // Re-show popover and verify activating click INSIDE the selected text rect IS preserved.
    act(() => {
      window.dispatchEvent(new MouseEvent('mouseup', { button: 0 }))
      document.dispatchEvent(new Event('selectionchange'))
    })
    // Re-select with changed endpoints to open again
    const range = document.createRange()
    range.setStart(selectedSpan.firstChild!, 0)
    range.setEnd(selectedSpan.firstChild!, 8)
    window.getSelection()?.removeAllRanges()
    window.getSelection()?.addRange(range)
    act(() => {
      document.dispatchEvent(new Event('selectionchange'))
      window.dispatchEvent(new MouseEvent('mouseup', { button: 0 }))
      vi.advanceTimersByTime(10)
    })
    expect(view.getByRole('toolbar', { hidden: true })).toBeTruthy()

    const insidePointerDown = new MouseEvent('pointerdown', {
      bubbles: true,
      cancelable: true,
      button: 0,
      clientX: 150,
      clientY: 110
    })
    const insideMouseDown = new MouseEvent('mousedown', {
      bubbles: true,
      cancelable: true,
      button: 0,
      clientX: 150,
      clientY: 110
    })
    act(() => {
      selectedSpan.dispatchEvent(insidePointerDown)
      selectedSpan.dispatchEvent(insideMouseDown)
    })

    expect(insideMouseDown.defaultPrevented).toBe(true)
    expect(view.getByRole('toolbar', { hidden: true })).toBeTruthy()
  })

  it('clears offered state when clicking Add to chat so subsequent window activation does not swallow clicks', () => {
    vi.useFakeTimers()
    const { view, selectedSpan, onAdd } = setupSelectionPopover()
    act(() => {
      vi.advanceTimersByTime(10)
    })
    const addButton = view.getByText('Add to chat')
    act(() => {
      fireEvent.click(addButton)
    })
    expect(onAdd).toHaveBeenCalledOnce()
    expect(view.queryByRole('toolbar', { hidden: true })).toBeNull()

    // Blur and click inside selectedSpan within grace window: must NOT preventDefault because popover was dismissed.
    vi.spyOn(document, 'hasFocus').mockReturnValue(false)
    act(() => {
      window.dispatchEvent(new Event('blur'))
    })
    vi.spyOn(document, 'hasFocus').mockReturnValue(true)
    act(() => {
      window.dispatchEvent(new Event('focus'))
    })
    const pd = new MouseEvent('pointerdown', {
      bubbles: true,
      cancelable: true,
      button: 0,
      clientX: 150,
      clientY: 110
    })
    const md = new MouseEvent('mousedown', {
      bubbles: true,
      cancelable: true,
      button: 0,
      clientX: 150,
      clientY: 110
    })
    act(() => {
      selectedSpan.dispatchEvent(pd)
      selectedSpan.dispatchEvent(md)
    })
    expect(md.defaultPrevented).toBe(false)
  })

  it('hides Add to chat button when canAdd is false and onSideChat is provided', () => {
    vi.useFakeTimers()
    const { view } = setupSelectionPopover({ canAdd: false, withSideChat: true })
    act(() => {
      vi.advanceTimersByTime(10)
    })
    expect(view.queryByText('Start side chat')).toBeTruthy()
    expect(view.queryByText('Add to chat')).toBeNull()
  })
})
