import type React from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import { clampNumber } from '@/lib/terminal/appearance/terminal-theme'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { useTranslate } from '@/i18n/use-translate'
import { SettingsRow, SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import type { SettingsSearchEntry } from '../search/settings-search'
import { AppearancePercentSlider } from './AppearancePercentSlider'
import { getWindowGlassEntriesByKey } from './appearance-window-glass-search'
import { ReduceVisualEffectsSetting } from './ReduceVisualEffectsSetting'
import { TilingModeRestartBanner } from './TilingModeRestartBanner'
import { WindowMaterialSetting } from './WindowMaterialSetting'

/** Each window surface on its own, for a look the single switch and opacity cannot reach. */
export function AppearanceWindowAdvancedRows({
  settings,
  updateSettings,
  tilingWindowModeEntry
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  tilingWindowModeEntry?: SettingsSearchEntry
}): React.JSX.Element {
  const t = useTranslate()
  const { material, backgroundOpacity } = getWindowGlassEntriesByKey(t)
  const hasNativeTitleBarOverlay = window.api?.ui?.hasNativeTitleBarOverlay
  const tilingModeRestartPending =
    typeof hasNativeTitleBarOverlay === 'boolean' &&
    (settings.linuxTilingWindowMode === true) !== !hasNativeTitleBarOverlay
  const surfaceOpacity = clampNumber(settings.terminalBackgroundOpacity ?? 1, 0, 1)

  return (
    <>
      {isWebClientLocation() ? null : (
        <SearchableSetting {...material} className="divide-y divide-border">
          <WindowMaterialSetting settings={settings} updateSettings={updateSettings} />
        </SearchableSetting>
      )}

      <SearchableSetting {...backgroundOpacity}>
        <SettingsRow
          label={backgroundOpacity.title}
          description={backgroundOpacity.description}
          control={
            <AppearancePercentSlider
              value={Math.round(surfaceOpacity * 100)}
              min={0}
              max={100}
              step={5}
              ariaLabel={backgroundOpacity.title}
              onPreview={(percent) => {
                const root = document.documentElement
                root.toggleAttribute('data-opacity-preview', percent !== null)
                root.style.setProperty(
                  '--karas-window-surface-opacity',
                  String(percent === null ? surfaceOpacity : percent / 100)
                )
              }}
              onCommit={(percent) => {
                document.documentElement.removeAttribute('data-opacity-preview')
                updateSettings({ terminalBackgroundOpacity: percent / 100 })
              }}
            />
          }
        />
      </SearchableSetting>

      <ReduceVisualEffectsSetting
        enabled={settings.reduceVisualEffects === true}
        updateSettings={updateSettings}
      />

      {tilingWindowModeEntry ? (
        <SearchableSetting {...tilingWindowModeEntry} className="space-y-2">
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
