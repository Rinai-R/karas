import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { createPortal } from 'react-dom'
import { autoUpdate, computePosition, flip, hide, offset, shift } from '@floating-ui/dom'
import { MessagesSquare, Quote } from 'lucide-react'
import { addViewportSizeChangeListener } from '@/lib/window-activity/viewport-size-change-listener'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { onWindowActiveChange, readWindowActive } from '@/lib/window-activity/use-window-active'
import { resolveNativeChatFontSizes } from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { isSelectionChangeFromCopyClamp } from '../../../../../shared/native-chat/input/quotes/native-chat-quote-selection'
import { isSameSelection, readSelectionEnds } from './selection-ends'

// Why: shown at once, a double-click's action would sit under the pointer and take the third click.
const DOUBLE_CLICK_SETTLE_MS = 500
// Window-focus events fire milliseconds before the activating click's pointerdown/mousedown on macOS.
const WINDOW_ACTIVATE_CLICK_GRACE_MS = 220

const SELECTION_RECT_HIT_SLOP_PX = 4

function isInteractivePressTarget(target: EventTarget | null): boolean {
  return (
    target instanceof Element &&
    target.closest(
      'button, a, input, textarea, select, [contenteditable="true"], [role="button"], [role="menuitem"], [role="tab"]'
    ) !== null
  )
}

function isPointInsideSelection(root: HTMLElement, x: number, y: number): boolean {
  const selection = window.getSelection()
  if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
    return false
  }
  const range = selection.getRangeAt(0)
  if (!root.contains(range.commonAncestorContainer)) {
    return false
  }
  const rects = Array.from(range.getClientRects())
  const candidates = rects.length > 0 ? rects : [range.getBoundingClientRect()]
  return candidates.some(
    (rect) =>
      rect.width > 0 &&
      rect.height > 0 &&
      x >= rect.left - SELECTION_RECT_HIT_SLOP_PX &&
      x <= rect.right + SELECTION_RECT_HIT_SLOP_PX &&
      y >= rect.top - SELECTION_RECT_HIT_SLOP_PX &&
      y <= rect.bottom + SELECTION_RECT_HIT_SLOP_PX
  )
}

type QuoteRequest = {
  text: string
  canAdd: boolean
  anchor: { getBoundingClientRect: () => DOMRect; contextElement?: Element }
}

function resolveSelectionActionFontSize(root: HTMLElement | null): number {
  if (!root) {
    return 14
  }
  const raw = getComputedStyle(root).getPropertyValue('--chat-font-size').trim()
  const parsed = Number.parseFloat(raw)
  if (!Number.isFinite(parsed) || parsed <= 0) {
    return 14
  }
  return Math.min(18, Math.max(12.5, Math.round(parsed * 0.92 * 2) / 2))
}

export type QuotableSelection = { text: string; range: Range; canAdd?: boolean }

/** Non-modal selection toolbar anchored above a settled selection via @floating-ui/dom. */
export function SelectionAddToChatPopover({
  rootRef,
  enabled,
  readQuotable,
  onSelectionSettled,
  onAdd,
  onSideChat
}: {
  rootRef: RefObject<HTMLElement | null>
  enabled: boolean
  readQuotable: (root: HTMLElement) => QuotableSelection | null
  /** Runs once per changed selection, before the offer is read. */
  onSelectionSettled?: (root: HTMLElement) => void
  /** `button` is where the offer was clicked, for a surface that opens a menu from it. */
  onAdd: (text: string, button: DOMRect) => void
  /** Starts or focuses a side chat seeded with the selected quote. */
  onSideChat?: (text: string) => void
}): React.JSX.Element | null {
  const t = useTranslate()
  const [request, setRequest] = useState<QuoteRequest | null>(null)
  const [fontSizePx, setFontSizePx] = useState(14)
  const configuredChatFontSize = useAppStoreKey(
    'settings',
    (s) => resolveNativeChatFontSizes(s).fontSize
  )
  const contentRef = useRef<HTMLDivElement>(null)
  const dismissRef = useRef<() => void>(() => setRequest(null))
  // Why: inline callbacks must not re-install the document listeners every render.
  const readLatestQuotable = useEffectEvent(readQuotable)
  const settleSelection = useEffectEvent((root: HTMLElement) => onSelectionSettled?.(root))

  useEffect(() => {
    const root = rootRef.current
    if (!enabled || !root) {
      return
    }
    let baseline = readSelectionEnds()
    let movedSinceBaseline = false
    const resetBaseline = (ends = readSelectionEnds()): void => {
      baseline = ends
      movedSinceBaseline = false
    }
    let timer: ReturnType<typeof setTimeout> | undefined
    let offered: string | null = null
    let windowInactive = !document.hasFocus() || readWindowActive() === false
    let activatingGraceUntil = 0
    let preservingActivatingPress = false
    const syncWindowActivity = (): void => {
      const mainActive = readWindowActive()
      const nextInactive = mainActive !== null ? !mainActive : !document.hasFocus()
      if (windowInactive && !nextInactive) {
        activatingGraceUntil = Date.now() + WINDOW_ACTIVATE_CLICK_GRACE_MS
      } else if (nextInactive) {
        activatingGraceUntil = 0
      }
      windowInactive = nextInactive
    }
    const show = (next: QuoteRequest | null): void => {
      offered = next?.text ?? null
      setRequest(next)
    }
    const close = (): void => {
      clearTimeout(timer)
      show(null)
    }
    dismissRef.current = close
    const onPointerDown = (event: PointerEvent): void => {
      if (event.target instanceof Node && contentRef.current?.contains(event.target)) {
        preservingActivatingPress = false
        activatingGraceUntil = 0
        return
      }
      const isActivating = windowInactive || Date.now() <= activatingGraceUntil
      const insideSelection =
        event.target instanceof Node &&
        root.contains(event.target) &&
        isPointInsideSelection(root, event.clientX, event.clientY)
      if (
        event.button === 0 &&
        offered !== null &&
        isActivating &&
        insideSelection &&
        !isInteractivePressTarget(event.target)
      ) {
        // First left-click back onto the active chat selection restores focus while keeping selection + toolbar.
        preservingActivatingPress = true
        activatingGraceUntil = 0
        return
      }
      preservingActivatingPress = false
      activatingGraceUntil = 0
      close()
      resetBaseline()
    }
    const onMouseDown = (event: MouseEvent): void => {
      if (
        preservingActivatingPress &&
        event.button === 0 &&
        event.target instanceof Node &&
        root.contains(event.target) &&
        isPointInsideSelection(root, event.clientX, event.clientY)
      ) {
        // Prevent Chromium from collapsing the text selection on the focus-restoring click.
        event.preventDefault()
      }
    }
    const offer = (delay = 0): void => {
      const live = readSelectionEnds()
      if (!movedSinceBaseline && isSameSelection(baseline, live)) {
        return
      }
      resetBaseline(live)
      settleSelection(root)
      clearTimeout(timer)
      timer = setTimeout(() => {
        const quotable = readLatestQuotable(root)
        if (!quotable) {
          show(null)
          return
        }
        const { text, range, canAdd = true } = quotable
        show({
          text,
          canAdd,
          anchor: {
            getBoundingClientRect: () => {
              const now = range.getBoundingClientRect()
              return new DOMRect(now.left + now.width / 2, now.top, 0, 0)
            },
            contextElement: range.startContainer.parentElement ?? undefined
          }
        })
      }, delay)
    }
    const resetActivatingPress = (): void => {
      preservingActivatingPress = false
    }
    const onMouseUp = (event: MouseEvent): void => {
      if (preservingActivatingPress) {
        preservingActivatingPress = false
        return
      }
      if (event.button === 0) {
        offer(event.detail === 2 ? DOUBLE_CLICK_SETTLE_MS : 0)
      }
    }
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === 'Escape' && offered !== null) {
        close()
      }
    }
    const onKeyUp = (): void => offer()
    const onSelectionChange = (event: Event): void => {
      if (isSelectionChangeFromCopyClamp(document, event)) {
        resetBaseline()
        return
      }
      if (!movedSinceBaseline && !isSameSelection(baseline, readSelectionEnds())) {
        movedSinceBaseline = true
      }
      if (offered !== null && readLatestQuotable(root)?.text !== offered) {
        show(null)
      }
    }
    const unsubscribeWindowActive = onWindowActiveChange(syncWindowActivity)
    window.addEventListener('focus', syncWindowActivity)
    window.addEventListener('blur', syncWindowActivity)
    document.addEventListener('pointerdown', onPointerDown, true)
    document.addEventListener('mousedown', onMouseDown, true)
    document.addEventListener('selectionchange', onSelectionChange)
    window.addEventListener('mouseup', onMouseUp)
    window.addEventListener('pointercancel', resetActivatingPress)
    document.addEventListener('keydown', onKeyDown)
    document.addEventListener('keyup', onKeyUp)
    const removeResizeListener = addViewportSizeChangeListener(close)
    return () => {
      dismissRef.current = () => setRequest(null)
      clearTimeout(timer)
      close()
      activatingGraceUntil = 0
      preservingActivatingPress = false
      unsubscribeWindowActive()
      window.removeEventListener('focus', syncWindowActivity)
      window.removeEventListener('blur', syncWindowActivity)
      document.removeEventListener('pointerdown', onPointerDown, true)
      document.removeEventListener('mousedown', onMouseDown, true)
      document.removeEventListener('selectionchange', onSelectionChange)
      window.removeEventListener('mouseup', onMouseUp)
      window.removeEventListener('pointercancel', resetActivatingPress)
      document.removeEventListener('keydown', onKeyDown)
      document.removeEventListener('keyup', onKeyUp)
      removeResizeListener()
    }
  }, [enabled, rootRef])

  useLayoutEffect(() => {
    if (request) {
      setFontSizePx(resolveSelectionActionFontSize(rootRef.current))
    }
  }, [configuredChatFontSize, request, rootRef])

  useLayoutEffect(() => {
    const floating = contentRef.current
    if (!request || !floating) {
      return
    }
    const updatePosition = (): void => {
      void computePosition(request.anchor, floating, {
        strategy: 'fixed',
        placement: 'top',
        middleware: [offset(8), flip({ padding: 8 }), shift({ padding: 8 }), hide()]
      }).then(({ x, y, middlewareData }) => {
        if (!floating.isConnected) {
          return
        }
        floating.style.left = `${Math.round(x)}px`
        floating.style.top = `${Math.round(y)}px`
        floating.style.visibility = middlewareData.hide?.referenceHidden ? 'hidden' : 'visible'
      })
    }
    updatePosition()
    return autoUpdate(request.anchor, floating, updatePosition)
  }, [request])

  if (!request) {
    return null
  }

  const showSideChat = onSideChat !== undefined
  const showAdd = request.canAdd
  if (!showSideChat && !showAdd) {
    return null
  }

  return createPortal(
    <div
      ref={contentRef}
      role="toolbar"
      data-focus-behavior="page"
      onMouseDown={(event) => event.preventDefault()}
      style={{
        position: 'fixed',
        left: 0,
        top: 0,
        visibility: 'hidden'
      }}
      className="z-[60] [-webkit-app-region:no-drag] rounded-lg border border-border bg-popover text-popover-foreground shadow-[0_16px_36px_rgba(0,0,0,0.24),inset_0_1px_0_rgba(255,255,255,0.14)] dark:shadow-[0_20px_44px_rgba(0,0,0,0.42),inset_0_1px_0_rgba(255,255,255,0.04)]"
    >
      <div
        className="flex items-center gap-[0.25em] p-[0.3em]"
        style={{ fontSize: `${fontSizePx}px` }}
      >
        {showSideChat ? (
          <button
            type="button"
            className="inline-flex h-[2.2em] shrink-0 cursor-pointer items-center justify-center gap-[0.45em] rounded-md px-[0.75em] font-medium whitespace-nowrap text-popover-foreground transition-colors outline-none hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring [&_svg]:pointer-events-none [&_svg]:size-[1.05em] [&_svg]:shrink-0"
            onClick={() => {
              dismissRef.current()
              window.getSelection()?.removeAllRanges()
              onSideChat(request.text)
            }}
          >
            <MessagesSquare />
            {t('components.native-chat.sideChat.askSelection', 'Start side chat')}
          </button>
        ) : null}
        {showSideChat && showAdd ? (
          <span aria-hidden className="mx-[0.2em] h-[1.15em] w-px bg-border/70" />
        ) : null}
        {showAdd ? (
          <button
            type="button"
            className="inline-flex h-[2.2em] shrink-0 cursor-pointer items-center justify-center gap-[0.45em] rounded-md px-[0.75em] font-medium whitespace-nowrap text-popover-foreground transition-colors outline-none hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring [&_svg]:pointer-events-none [&_svg]:size-[1.05em] [&_svg]:shrink-0"
            onClick={(event) => {
              dismissRef.current()
              onAdd(request.text, event.currentTarget.getBoundingClientRect())
            }}
          >
            <Quote />
            {t('components.native-chat.addSelectionToChat', 'Add to chat')}
          </button>
        ) : null}
      </div>
    </div>,
    document.body
  )
}
