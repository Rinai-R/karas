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

function isInteractivePressTarget(target: EventTarget | null): boolean {
  return (
    target instanceof Element &&
    target.closest(
      'button, a, input, textarea, select, [contenteditable="true"], [role="button"], [role="menuitem"], [role="tab"]'
    ) !== null
  )
}

type QuoteRequest = {
  text: string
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

export type QuotableSelection = { text: string; range: Range }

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
    let timer: number | undefined
    let offered: string | null = null
    let windowInactive = !document.hasFocus() || readWindowActive() === false
    let activatingClickPending = false
    let activatingClickTimer: number | undefined
    let preservingActivatingPress = false
    const clearActivatingGrace = (): void => {
      activatingClickPending = false
      window.clearTimeout(activatingClickTimer)
    }
    const syncWindowActivity = (): void => {
      const mainActive = readWindowActive()
      const nextInactive = mainActive !== null ? !mainActive : !document.hasFocus()
      if (windowInactive && !nextInactive) {
        activatingClickPending = true
        window.clearTimeout(activatingClickTimer)
        activatingClickTimer = window.setTimeout(() => {
          activatingClickPending = false
        }, WINDOW_ACTIVATE_CLICK_GRACE_MS)
      } else if (nextInactive) {
        clearActivatingGrace()
      }
      windowInactive = nextInactive
    }
    const show = (next: QuoteRequest | null): void => {
      offered = next?.text ?? null
      setRequest(next)
    }
    const close = (): void => {
      window.clearTimeout(timer)
      show(null)
    }
    const onPointerDown = (event: PointerEvent): void => {
      if (event.target instanceof Node && contentRef.current?.contains(event.target)) {
        preservingActivatingPress = false
        clearActivatingGrace()
        return
      }
      const isActivating = windowInactive || activatingClickPending
      if (
        event.button === 0 &&
        offered !== null &&
        isActivating &&
        !isInteractivePressTarget(event.target)
      ) {
        // First left-click back into an unfocused window restores focus while keeping selection + toolbar.
        preservingActivatingPress = true
        clearActivatingGrace()
        return
      }
      preservingActivatingPress = false
      clearActivatingGrace()
      close()
      resetBaseline()
    }
    const onMouseDown = (event: MouseEvent): void => {
      if (preservingActivatingPress && event.button === 0) {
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
      window.clearTimeout(timer)
      timer = window.setTimeout(() => {
        const quotable = readLatestQuotable(root)
        if (!quotable) {
          show(null)
          return
        }
        const { text, range } = quotable
        show({
          text,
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
      close()
      clearActivatingGrace()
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

  return createPortal(
    <div
      ref={contentRef}
      role="toolbar"
      data-focus-behavior="page"
      onMouseDown={(event) => event.preventDefault()}
      style={
        {
          position: 'fixed',
          left: 0,
          top: 0,
          visibility: 'hidden',
          WebkitAppRegion: 'no-drag'
        } as React.CSSProperties
      }
      className="z-[60] rounded-lg border border-border bg-popover text-popover-foreground shadow-[0_16px_36px_rgba(0,0,0,0.24),inset_0_1px_0_rgba(255,255,255,0.14)] dark:shadow-[0_20px_44px_rgba(0,0,0,0.42),inset_0_1px_0_rgba(255,255,255,0.04)]"
    >
      <div
        className="flex items-center gap-[0.25em] p-[0.3em]"
        style={{ fontSize: `${fontSizePx}px` }}
      >
        {onSideChat ? (
          <>
            <button
              type="button"
              className="inline-flex h-[2.2em] shrink-0 cursor-pointer items-center justify-center gap-[0.45em] rounded-md px-[0.75em] font-medium whitespace-nowrap text-popover-foreground transition-colors outline-none hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring [&_svg]:pointer-events-none [&_svg]:size-[1.05em] [&_svg]:shrink-0"
              onClick={() => {
                setRequest(null)
                window.getSelection()?.removeAllRanges()
                onSideChat(request.text)
              }}
            >
              <MessagesSquare />
              {t('components.native-chat.sideChat.askSelection', 'Start side chat')}
            </button>
            <span aria-hidden className="mx-[0.2em] h-[1.15em] w-px bg-border/70" />
          </>
        ) : null}
        <button
          type="button"
          className="inline-flex h-[2.2em] shrink-0 cursor-pointer items-center justify-center gap-[0.45em] rounded-md px-[0.75em] font-medium whitespace-nowrap text-popover-foreground transition-colors outline-none hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring [&_svg]:pointer-events-none [&_svg]:size-[1.05em] [&_svg]:shrink-0"
          onClick={(event) => {
            setRequest(null)
            onAdd(request.text, event.currentTarget.getBoundingClientRect())
          }}
        >
          <Quote />
          {t('components.native-chat.addSelectionToChat', 'Add to chat')}
        </button>
      </div>
    </div>,
    document.body
  )
}
