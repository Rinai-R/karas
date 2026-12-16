import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject
} from 'react'
import { MessagesSquare, Quote } from 'lucide-react'
import { Popover, PopoverAnchor, PopoverContent } from '@/components/ui/popover'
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

/** Offers "Add to chat" beside a settled selection inside `rootRef` that `readQuotable` accepts. */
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
}): React.JSX.Element {
  const t = useTranslate()
  const [request, setRequest] = useState<QuoteRequest | null>(null)
  const [fontSizePx, setFontSizePx] = useState(14)
  const configuredChatFontSize = useAppStoreKey(
    'settings',
    (s) => resolveNativeChatFontSizes(s).fontSize
  )
  const contentRef = useRef<HTMLDivElement>(null)
  const preserveActivatingPressRef = useRef(false)
  // Radix defers outside dismissal to the click after mouseup, so the keep lasts past mouseup.
  const preservedPressAtRef = useRef(0)
  const virtualRef = useMemo(() => ({ current: request?.anchor ?? null }), [request])
  // Why: inline callbacks must not re-install the document listeners every render.
  const readLatestQuotable = useEffectEvent(readQuotable)
  const settleSelection = useEffectEvent((root: HTMLElement) => onSelectionSettled?.(root))

  useEffect(() => {
    const root = rootRef.current
    if (!enabled || !root) {
      return
    }
    // The selection last offered or left alone; an offer runs only once the selection has moved since.
    let baseline = readSelectionEnds()
    // Re-dragging the baseline range moves the selection away and back, which a compare alone misses.
    let movedSinceBaseline = false
    const resetBaseline = (ends = readSelectionEnds()): void => {
      baseline = ends
      movedSinceBaseline = false
    }
    let timer: number | undefined
    // The offered text, mirrored here so a selection change can compare it outside a state updater.
    let offered: string | null = null
    let windowInactive = !document.hasFocus() || readWindowActive() === false
    let activatingClickPending = false
    let activatingClickTimer: number | undefined
    let swallowActivatingMouseUp = false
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
    const isWindowActivatingPress = (): boolean => windowInactive || activatingClickPending
    const show = (next: QuoteRequest | null): void => {
      offered = next?.text ?? null
      setRequest(next)
    }
    const close = (): void => {
      window.clearTimeout(timer)
      show(null)
    }
    const shouldPreserveForWindowActivate = (target: EventTarget | null): boolean =>
      offered !== null &&
      isWindowActivatingPress() &&
      !(target instanceof Node && contentRef.current?.contains(target)) &&
      !isInteractivePressTarget(target)
    const onPointerDown = (event: PointerEvent): void => {
      if (event.target instanceof Node && contentRef.current?.contains(event.target)) {
        preserveActivatingPressRef.current = false
        clearActivatingGrace()
        return
      }
      if (event.button === 0 && shouldPreserveForWindowActivate(event.target)) {
        // First left-click back into an unfocused window restores focus while keeping selection + toolbar.
        preserveActivatingPressRef.current = true
        preservedPressAtRef.current = Date.now()
        swallowActivatingMouseUp = true
        clearActivatingGrace()
        return
      }
      preserveActivatingPressRef.current = false
      clearActivatingGrace()
      close()
      resetBaseline()
    }
    const onMouseDown = (event: MouseEvent): void => {
      if (preserveActivatingPressRef.current && event.button === 0) {
        // Prevent Chromium from collapsing the text selection on the focus-restoring click.
        event.preventDefault()
      }
    }
    const offer = (delay = 0): void => {
      // A press or key that left the selection as it was (a scrollbar, a timestamp) selected nothing.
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
            // Why: lets the popover follow the text's scroller, and hide once it is clipped.
            contextElement: range.startContainer.parentElement ?? undefined
          }
        })
      }, delay)
    }
    const resetActivatingPress = (): void => {
      swallowActivatingMouseUp = false
      preserveActivatingPressRef.current = false
    }
    const onMouseUp = (event: MouseEvent): void => {
      if (swallowActivatingMouseUp) {
        resetActivatingPress()
        return
      }
      if (event.button === 0) {
        offer(event.detail === 2 ? DOUBLE_CLICK_SETTLE_MS : 0)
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
    document.addEventListener('keyup', onKeyUp)
    const removeResizeListener = addViewportSizeChangeListener(close)
    return () => {
      close()
      clearActivatingGrace()
      resetActivatingPress()
      unsubscribeWindowActive()
      window.removeEventListener('focus', syncWindowActivity)
      window.removeEventListener('blur', syncWindowActivity)
      document.removeEventListener('pointerdown', onPointerDown, true)
      document.removeEventListener('mousedown', onMouseDown, true)
      document.removeEventListener('selectionchange', onSelectionChange)
      window.removeEventListener('mouseup', onMouseUp)
      window.removeEventListener('pointercancel', resetActivatingPress)
      document.removeEventListener('keyup', onKeyUp)
      removeResizeListener()
    }
  }, [enabled, rootRef])

  useLayoutEffect(() => {
    if (request) {
      setFontSizePx(resolveSelectionActionFontSize(rootRef.current))
    }
  }, [configuredChatFontSize, request, rootRef])

  return (
    <Popover open={request !== null} onOpenChange={(open) => !open && setRequest(null)}>
      <PopoverAnchor virtualRef={virtualRef} />
      {request ? (
        <PopoverContent
          ref={contentRef}
          align="center"
          side="top"
          sideOffset={8}
          collisionPadding={8}
          hideWhenDetached
          onOpenAutoFocus={(event) => event.preventDefault()}
          onCloseAutoFocus={(event) => event.preventDefault()}
          // Keep the floating toolbar alive when switching windows or on the first focus-restoring click.
          onFocusOutside={(event) => event.preventDefault()}
          onPointerDownOutside={(event) => {
            if (
              preserveActivatingPressRef.current ||
              Date.now() - preservedPressAtRef.current < 1000
            ) {
              preservedPressAtRef.current = 0
              event.preventDefault()
            }
          }}
          onInteractOutside={(event) => {
            if (Date.now() - preservedPressAtRef.current < 1000) {
              event.preventDefault()
            }
          }}
          // Keeps the selection, and the focus, where they are until the quote is taken.
          onMouseDown={(event) => event.preventDefault()}
          // Never takes focus itself, so it must not keep the composer from taking it.
          data-focus-behavior="page"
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
                // Taken or not (the composer may have locked since), the offer is spent.
                setRequest(null)
                onAdd(request.text, event.currentTarget.getBoundingClientRect())
              }}
            >
              <Quote />
              {t('components.native-chat.addSelectionToChat', 'Add to chat')}
            </button>
          </div>
        </PopoverContent>
      ) : null}
    </Popover>
  )
}
