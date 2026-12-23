import type React from 'react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  MAX_WINDOW_CHROME_OPACITY,
  MIN_WINDOW_CHROME_OPACITY,
  normalizeWindowChromeOpacity,
  resolveWindowMaterial
} from '../../../../../shared/app-lifecycle/windows/window-material'
import {
  activeWindowMaterial,
  rendererWindowMaterialHost
} from '@/app-shell/appearance/window-material-runtime'
import { readPrefersReducedTransparency } from '@/hooks/theme/use-reduce-visual-effects'
import { useTranslate } from '@/i18n/use-translate'
import { SettingsRow, SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { SearchableSetting } from '../section-layout/SearchableSetting'
import { AppearancePercentSlider } from './AppearancePercentSlider'
import { getWindowGlassEntriesByKey } from './appearance-window-glass-search'
import {
  glassWindowMaterial,
  selectedWindowMaterial,
  windowGlassNotice
} from './window-glass-state'
import { WindowMaterialRestartRow } from './WindowMaterialRestartRow'

/** One switch and one opacity for the whole window; the separate surfaces sit under Advanced. */
export function AppearanceWindowGlassSection({
  settings,
  updateSettings,
  forceVisiblePrimary = false
}: {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
  forceVisiblePrimary?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const entries = getWindowGlassEntriesByKey(t)
  const host = rendererWindowMaterialHost()
  const material = selectedWindowMaterial(settings, host)
  const glassMaterial = glassWindowMaterial(host)
  const restartPending =
    resolveWindowMaterial(settings, host, readPrefersReducedTransparency()) !==
    activeWindowMaterial()
  const surfaceOpacity = settings.terminalBackgroundOpacity ?? 1
  const chromeOpacity = normalizeWindowChromeOpacity(settings.windowChromeOpacity) ?? surfaceOpacity
  const previewOpacity = (percent: number | null): void => {
    const root = document.documentElement
    root.toggleAttribute('data-opacity-preview', percent !== null)
    root.style.setProperty(
      '--karas-window-surface-opacity',
      String(percent === null ? surfaceOpacity : percent / 100)
    )
    root.style.setProperty(
      '--karas-window-chrome-opacity',
      String(percent === null ? chromeOpacity : percent / 100)
    )
  }

  return (
    <>
      <SearchableSetting
        id={entries.glass.targetSectionId}
        {...entries.glass}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsSwitchRow
          label={entries.glass.title}
          description={windowGlassNotice(settings, host, t) ?? entries.glass.description}
          checked={glassMaterial !== null && material === glassMaterial}
          disabled={glassMaterial === null}
          onChange={(checked) =>
            updateSettings({ windowMaterial: checked && glassMaterial ? glassMaterial : 'off' })
          }
        />
      </SearchableSetting>

      {restartPending ? <WindowMaterialRestartRow /> : null}

      <SearchableSetting
        id={entries.opacity.targetSectionId}
        {...entries.opacity}
        forceVisible={forceVisiblePrimary}
      >
        <SettingsRow
          label={entries.opacity.title}
          control={
            material === 'off' ? (
              <span className="text-settings-detail text-muted-foreground">
                {t('settings.pages.appearance.solidWindow', 'Solid · 100%')}
              </span>
            ) : (
              <AppearancePercentSlider
                value={Math.round(surfaceOpacity * 100)}
                min={MIN_WINDOW_CHROME_OPACITY * 100}
                max={MAX_WINDOW_CHROME_OPACITY * 100}
                ariaLabel={entries.opacity.title}
                onPreview={previewOpacity}
                onCommit={(percent) => {
                  document.documentElement.removeAttribute('data-opacity-preview')
                  updateSettings({
                    terminalBackgroundOpacity: percent / 100,
                    windowChromeOpacity: percent / 100,
                    windowChromeTranslucent: true
                  })
                }}
              />
            )
          }
        />
      </SearchableSetting>
    </>
  )
}
