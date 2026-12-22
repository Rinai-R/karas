import type React from 'react'
import { useEffect, useRef, useState } from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { clampNumber } from '@/lib/terminal/appearance/terminal-theme'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { useTranslate } from '@/i18n/use-translate'
import { Button } from '../../ui/button'
import { Slider } from '../../ui/slider'
import { SettingsRow, SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import type { SettingsSearchEntry } from '../search/settings-search'
import { getReduceVisualEffectsEntries } from './appearance-reduce-visual-effects-search'
import { getWindowGlassEntries } from './appearance-window-glass-search'
import { ReduceVisualEffectsSetting } from './ReduceVisualEffectsSetting'
import { TilingModeRestartBanner } from './TilingModeRestartBanner'
import { WindowMaterialSetting } from './WindowMaterialSetting'

type AppearanceWindowGlassSectionProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  tilingWindowModeEntry?: SettingsSearchEntry
  forceVisiblePrimary?: boolean
}

function WindowOpacitySlider({
  value,
  ariaLabel,
  onChange
}: {
  value: number
  ariaLabel: string
  onChange: (value: number) => void
}): React.JSX.Element {
  const t = useTranslate()
  const [draft, setDraft] = useState({ saved: value, current: value })
  if (draft.saved !== value) {
    setDraft({ saved: value, current: value })
  }
  const previewDirtyRef = useRef(false)
  const savedValueRef = useRef(value)
  useEffect(() => {
    savedValueRef.current = value
  }, [value])
  useEffect(() => {
    return () => {
      if (previewDirtyRef.current) {
        previewDirtyRef.current = false
        document.documentElement.removeAttribute('data-opacity-preview')
        document.documentElement.style.setProperty(
          '--karas-window-surface-opacity',
          String(savedValueRef.current)
        )
      }
    }
  }, [])
  const rollbackPreview = (): void => {
    if (!previewDirtyRef.current) {
      return
    }
    previewDirtyRef.current = false
    document.documentElement.removeAttribute('data-opacity-preview')
    setDraft({ saved: value, current: value })
    document.documentElement.style.setProperty('--karas-window-surface-opacity', String(value))
  }
  const pct = Math.round(draft.current * 100)
  return (
    <div className="flex items-center gap-2.5">
      <Slider
        aria-label={ariaLabel}
        className="w-36"
        min={0}
        max={1}
        step={0.05}
        value={[draft.current]}
        onValueChange={([next]) => {
          if (typeof next === 'number') {
            previewDirtyRef.current = true
            document.documentElement.setAttribute('data-opacity-preview', '')
            setDraft({ saved: value, current: next })
            document.documentElement.style.setProperty(
              '--karas-window-surface-opacity',
              String(next)
            )
          }
        }}
        onValueCommit={([next]) => {
          if (typeof next === 'number') {
            previewDirtyRef.current = false
            document.documentElement.removeAttribute('data-opacity-preview')
            const clamped = clampNumber(Math.round(next * 100) / 100, 0, 1)
            setDraft({ saved: clamped, current: clamped })
            onChange(clamped)
          }
        }}
        onPointerCancel={rollbackPreview}
        onBlur={rollbackPreview}
      />
      <span className="w-10 text-right font-mono text-xs tabular-nums text-muted-foreground">
        {pct}%
      </span>
      {value < 1 ? (
        <Button type="button" variant="ghost" size="xs" onClick={() => onChange(1)}>
          {t('settings.appearance.chat.reset', 'Reset')}
        </Button>
      ) : null}
    </div>
  )
}

/** Global window material, macOS vibrancy, translucency opacity, and visual effects settings. */
export function AppearanceWindowGlassSection({
  settings,
  updateSettings,
  tilingWindowModeEntry,
  forceVisiblePrimary = false
}: AppearanceWindowGlassSectionProps): React.JSX.Element {
  const t = useTranslate()
  const [materialEntry, opacityEntry] = getWindowGlassEntries(t)
  const reduceVisualEffectsEntry = getReduceVisualEffectsEntries()[0]
  const hasNativeTitleBarOverlay = window.api?.ui?.hasNativeTitleBarOverlay
  const tilingModeRestartPending =
    typeof hasNativeTitleBarOverlay === 'boolean' &&
    (settings.linuxTilingWindowMode === true) !== !hasNativeTitleBarOverlay
  const windowOpacity = clampNumber(settings.terminalBackgroundOpacity ?? 1, 0, 1)

  return (
    <>
      {isWebClientLocation() ? null : (
        <SearchableSetting
          title={materialEntry.title}
          description={materialEntry.description}
          keywords={materialEntry.keywords}
          className="space-y-3 py-2"
          forceVisible={forceVisiblePrimary}
        >
          <WindowMaterialSetting settings={settings} updateSettings={updateSettings} />
        </SearchableSetting>
      )}

      <SearchableSetting
        title={opacityEntry.title}
        description={opacityEntry.description}
        keywords={opacityEntry.keywords}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={opacityEntry.title}
          description={opacityEntry.description}
          control={
            <WindowOpacitySlider
              value={windowOpacity}
              ariaLabel={opacityEntry.title}
              onChange={(next) => updateSettings({ terminalBackgroundOpacity: next })}
            />
          }
        />
      </SearchableSetting>

      <ReduceVisualEffectsSetting
        entry={reduceVisualEffectsEntry}
        enabled={settings.reduceVisualEffects === true}
        updateSettings={updateSettings}
        forceVisible={forceVisiblePrimary}
      />

      {tilingWindowModeEntry ? (
        <SearchableSetting
          {...tilingWindowModeEntry}
          className="space-y-2"
          forceVisible={forceVisiblePrimary}
        >
          <SettingsSwitchRow
            label={tilingWindowModeEntry.title}
            description={tilingWindowModeEntry.description}
            checked={settings.linuxTilingWindowMode === true}
            onChange={() =>
              updateSettings({ linuxTilingWindowMode: settings.linuxTilingWindowMode !== true })
            }
          />
          {tilingModeRestartPending ? <TilingModeRestartBanner /> : null}
        </SearchableSetting>
      ) : null}
    </>
  )
}
