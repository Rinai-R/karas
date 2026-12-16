import { useCallback, useRef, useState, type PointerEvent, type RefObject } from 'react'
import { cn } from '@/lib/class-names'
import { useTranslate } from '@/i18n/use-translate'
import {
  MAX_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX,
  MIN_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX
} from '../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { writeNativeChatAppearance } from './native-chat-appearance-write'

const FULL_WIDTH_SNAP_PX = 20
const DEFAULT_REM_PX = 16

type DragSide = 'left' | 'right'

type DragState = {
  side: DragSide
  pointerId: number
  startX: number
  startWidthPx: number
  containerWidthPx: number
  currentWidthPx: number | 'full'
}

function measureCurrentColumnWidthPx(root: HTMLElement, containerWidthPx: number): number {
  const raw = getComputedStyle(root).getPropertyValue('--chat-content-max-width').trim()
  if (raw.endsWith('px')) {
    const parsed = Number.parseFloat(raw)
    if (Number.isFinite(parsed)) {
      return Math.min(containerWidthPx, Math.max(MIN_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX, parsed))
    }
  }
  if (raw.endsWith('rem')) {
    const parsed = Number.parseFloat(raw)
    const rootFontPx = Number.parseFloat(getComputedStyle(document.documentElement).fontSize)
    const remPx = Number.isFinite(rootFontPx) && rootFontPx > 0 ? rootFontPx : DEFAULT_REM_PX
    if (Number.isFinite(parsed)) {
      return Math.min(
        containerWidthPx,
        Math.max(MIN_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX, parsed * remPx)
      )
    }
  }
  return containerWidthPx
}

/** Symmetric left/right edge drag rails for resizing the centered chat transcript column. */
export function NativeChatColumnWidthHandles({
  rootRef
}: {
  rootRef: RefObject<HTMLDivElement | null>
}): React.JSX.Element {
  const t = useTranslate()
  const dragRef = useRef<DragState | null>(null)
  const [activeDrag, setActiveDrag] = useState<{
    side: DragSide
    label: string
  } | null>(null)

  const handlePointerDown = useCallback(
    (side: DragSide) => (event: PointerEvent<HTMLDivElement>) => {
      if (event.button !== 0) {
        return
      }
      const root = rootRef.current
      if (!root) {
        return
      }
      const containerWidthPx = root.clientWidth
      if (containerWidthPx <= MIN_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX) {
        return
      }
      event.preventDefault()
      event.currentTarget.setPointerCapture(event.pointerId)
      const startWidthPx = Math.round(measureCurrentColumnWidthPx(root, containerWidthPx))
      dragRef.current = {
        side,
        pointerId: event.pointerId,
        startX: event.clientX,
        startWidthPx,
        containerWidthPx,
        currentWidthPx:
          startWidthPx >= containerWidthPx - FULL_WIDTH_SNAP_PX ? 'full' : startWidthPx
      }
      setActiveDrag({
        side,
        label: startWidthPx >= containerWidthPx - FULL_WIDTH_SNAP_PX ? '100%' : `${startWidthPx}px`
      })
    },
    [rootRef]
  )

  const handlePointerMove = useCallback(
    (event: PointerEvent<HTMLDivElement>) => {
      const drag = dragRef.current
      const root = rootRef.current
      if (!drag || !root || drag.pointerId !== event.pointerId) {
        return
      }
      const deltaPx = (event.clientX - drag.startX) * (drag.side === 'right' ? 2 : -2)
      const maxAllowedPx = Math.min(drag.containerWidthPx, MAX_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX)
      const rawPx = Math.round(drag.startWidthPx + deltaPx)
      if (rawPx >= drag.containerWidthPx - FULL_WIDTH_SNAP_PX) {
        drag.currentWidthPx = 'full'
        root.style.setProperty('--chat-content-max-width', '100%')
        setActiveDrag({ side: drag.side, label: '100%' })
        return
      }
      const clampedPx = Math.max(
        MIN_NATIVE_CHAT_CONTENT_MAX_WIDTH_PX,
        Math.min(maxAllowedPx, rawPx)
      )
      drag.currentWidthPx = clampedPx
      root.style.setProperty('--chat-content-max-width', `${clampedPx}px`)
      setActiveDrag({ side: drag.side, label: `${clampedPx}px` })
    },
    [rootRef]
  )

  const finishDrag = useCallback((event: PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current
    if (!drag || drag.pointerId !== event.pointerId) {
      return
    }
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId)
    }
    const finalWidth = drag.currentWidthPx
    dragRef.current = null
    setActiveDrag(null)
    if (finalWidth === 'full') {
      void writeNativeChatAppearance((current) => ({
        ...current,
        width: 'full',
        contentMaxWidthPx: undefined
      }))
      return
    }
    void writeNativeChatAppearance((current) => ({
      ...current,
      contentMaxWidthPx: finalWidth
    }))
  }, [])

  const handleDoubleClick = useCallback(() => {
    void writeNativeChatAppearance((current) => ({
      ...current,
      width: 'wide',
      contentMaxWidthPx: undefined
    }))
  }, [])

  const hint = t(
    'components.native-chat.dragWidthHint',
    'Drag to resize chat width · Double-click to reset'
  )

  return (
    <>
      {(['left', 'right'] as const).map((side) => {
        const dragging = activeDrag?.side === side
        return (
          <div
            key={side}
            role="separator"
            aria-orientation="vertical"
            aria-label={hint}
            title={hint}
            data-native-chat-width-handle={side}
            onPointerDown={handlePointerDown(side)}
            onPointerMove={handlePointerMove}
            onPointerUp={finishDrag}
            onPointerCancel={finishDrag}
            onDoubleClick={handleDoubleClick}
            style={
              side === 'left'
                ? { left: 'max(0px, calc((100% - var(--chat-content-max-width)) / 2 - 6px))' }
                : { right: 'max(0px, calc((100% - var(--chat-content-max-width)) / 2 - 6px))' }
            }
            className="group/col-resize absolute top-12 bottom-3 z-20 flex w-3 cursor-col-resize touch-none items-center justify-center select-none"
          >
            <span
              aria-hidden="true"
              className={cn(
                'h-full w-0.5 rounded-full transition-colors',
                dragging
                  ? 'bg-muted-foreground/70'
                  : 'bg-transparent group-hover/col-resize:bg-border'
              )}
            />
          </div>
        )
      })}
      {activeDrag ? (
        <div
          aria-live="polite"
          className="pointer-events-none absolute top-3 left-1/2 z-30 -translate-x-1/2 rounded-md border border-border bg-popover px-2 py-0.5 font-mono text-2xs text-popover-foreground shadow-xs"
        >
          {activeDrag.label}
        </div>
      ) : null}
    </>
  )
}
