import type React from 'react'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Slider } from '../../ui/slider'

/** A percentage that saves on release; `onPreview(null)` means the drag ended without a pick. */
export function AppearancePercentSlider({
  value,
  min,
  max,
  step = 1,
  ariaLabel,
  disabled = false,
  onPreview,
  onCommit
}: {
  value: number
  min: number
  max: number
  step?: number
  ariaLabel: string
  disabled?: boolean
  onPreview?: (percent: number | null) => void
  onCommit: (percent: number) => void
}): React.JSX.Element {
  const [draft, setDraft] = useState({ saved: value, current: value })
  if (draft.saved !== value) {
    setDraft({ saved: value, current: value })
  }
  const previewingRef = useRef(false)
  const onPreviewRef = useRef(onPreview)
  useLayoutEffect(() => {
    onPreviewRef.current = onPreview
  })
  useEffect(
    () => () => {
      if (previewingRef.current) {
        previewingRef.current = false
        onPreviewRef.current?.(null)
      }
    },
    []
  )
  const rollback = (): void => {
    if (!previewingRef.current) {
      return
    }
    previewingRef.current = false
    setDraft({ saved: value, current: value })
    onPreview?.(null)
  }
  return (
    <div className="flex items-center gap-2.5">
      <Slider
        className="w-36"
        disabled={disabled}
        min={min}
        max={max}
        step={step}
        value={[draft.current]}
        thumbLabels={[ariaLabel]}
        onValueChange={([next]) => {
          if (typeof next === 'number') {
            previewingRef.current = true
            setDraft({ saved: value, current: next })
            onPreview?.(next)
          }
        }}
        onValueCommit={([next]) => {
          if (typeof next === 'number') {
            previewingRef.current = false
            setDraft({ saved: value, current: next })
            onCommit(next)
          }
        }}
        onPointerCancel={rollback}
        onBlur={rollback}
      />
      <span className="w-10 text-right text-settings-detail tabular-nums text-muted-foreground">
        {draft.current}%
      </span>
    </div>
  )
}
