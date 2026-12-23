import { useEffect, useState, useCallback } from 'react'
import { Button } from '../../ui/button'
import { Minus, Plus, RotateCcw } from 'lucide-react'
import { applyUIZoom } from '@/app-shell/chrome/ui-zoom'
import { subscribeTerminalZoom } from '@/app-shell/chrome/zoom-dispatch'
import {
  UI_ZOOM_STEP as ZOOM_STEP,
  UI_ZOOM_MIN as ZOOM_MIN,
  UI_ZOOM_MAX as ZOOM_MAX,
  zoomLevelToPercent
} from '../../../../../shared/app-lifecycle/windows/ui-zoom-level'
import { useTranslate } from '@/i18n/use-translate'

export function UIZoomControl(): React.JSX.Element {
  const t = useTranslate()
  const [zoomLevel, setZoomLevel] = useState(() => window.api.ui.getZoomLevel())

  useEffect(() => {
    return subscribeTerminalZoom(() => {
      setZoomLevel(window.api.ui.getZoomLevel())
    })
  }, [])

  const applyZoom = useCallback((level: number) => {
    const clamped = Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, level))
    applyUIZoom(clamped)
    setZoomLevel(clamped)
    window.api.ui.set({ uiZoomLevel: clamped })
  }, [])

  const percent = zoomLevelToPercent(zoomLevel)

  return (
    <div className="flex flex-wrap items-center justify-end gap-1.5">
      <Button
        variant="ghost-muted"
        size="sm"
        onClick={() => applyZoom(0)}
        disabled={zoomLevel === 0}
        // Kept in place while unused, so the stepper never moves.
        className={zoomLevel === 0 ? 'invisible' : undefined}
      >
        <RotateCcw className="size-3" />
        {t('auto.components.settings.UIZoomControl.c2c64b24d0', 'Reset')}
      </Button>
      <div className="flex items-center rounded-md bg-foreground/5">
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={() => applyZoom(zoomLevel - ZOOM_STEP)}
          disabled={zoomLevel <= ZOOM_MIN}
          aria-label={t('settings.appearance.uiZoom.zoomOut', 'Zoom out')}
        >
          <Minus className="size-3" />
        </Button>
        <span className="w-12 text-center text-settings-detail tabular-nums text-foreground">
          {percent}%
        </span>
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={() => applyZoom(zoomLevel + ZOOM_STEP)}
          disabled={zoomLevel >= ZOOM_MAX}
          aria-label={t('settings.appearance.uiZoom.zoomIn', 'Zoom in')}
        >
          <Plus className="size-3" />
        </Button>
      </div>
    </div>
  )
}
