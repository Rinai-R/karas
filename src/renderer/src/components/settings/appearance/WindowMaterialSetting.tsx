import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  MAX_WINDOW_CHROME_OPACITY,
  MIN_WINDOW_CHROME_OPACITY,
  normalizeWindowChromeOpacity,
  resolveWindowBlurVibrancy,
  selectableWindowMaterials,
  WINDOW_BLUR_VIBRANCIES,
  type WindowBlurVibrancy,
  type WindowMaterial,
  type WindowMaterialHost
} from '../../../../../shared/app-lifecycle/windows/window-material'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../ui/select'
import {
  SettingsRow,
  SettingsSegmentedControl,
  SettingsSwitchRow
} from '../form-controls/SettingsFormControls'
import { rendererWindowMaterialHost } from '@/app-shell/appearance/window-material-runtime'
import { useTranslate, type Translate } from '@/i18n/use-translate'
import { AppearancePercentSlider } from './AppearancePercentSlider'
import { selectedWindowMaterial, windowGlassNotice } from './window-glass-state'

type WindowMaterialSettingProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
}

function blurVibrancyLabel(vibrancy: WindowBlurVibrancy, t: Translate): string {
  switch (vibrancy) {
    case 'sidebar':
      return t('settings.windowMaterial.vibrancy.sidebar', 'Sidebar (light frost)')
    case 'hud':
      return t('settings.windowMaterial.vibrancy.hud', 'HUD (deep frost)')
    case 'popover':
      return t('settings.windowMaterial.vibrancy.popover', 'Popover (crisp frost)')
    case 'fullscreen-ui':
      return t('settings.windowMaterial.vibrancy.fullscreenUi', 'Fullscreen UI (heavy frost)')
    case 'under-window':
      return t('settings.windowMaterial.vibrancy.underWindow', 'Under window (standard)')
  }
}

function windowMaterialLabel(
  material: WindowMaterial,
  host: WindowMaterialHost,
  t: Translate
): string {
  if (material === 'off') {
    return t('settings.windowMaterial.off', 'Opaque')
  }
  if (material === 'translucent') {
    return t('settings.windowMaterial.translucent', 'Translucent')
  }
  return host.platform === 'win32'
    ? t('settings.windowMaterial.acrylic', 'Acrylic blur')
    : t('settings.windowMaterial.blur', 'Blurred')
}

/** Desktop main window only; the web client cannot create or restart the host's window. */
export function WindowMaterialSetting({
  settings,
  updateSettings
}: WindowMaterialSettingProps): React.JSX.Element {
  const t = useTranslate()
  const host = rendererWindowMaterialHost()
  const selectable = selectableWindowMaterials(host)
  const label = t('settings.windowMaterial.fc2ba9b528', 'Window material')
  const blurStyleLabel = t('settings.windowMaterial.blurStyle', 'Blur style')
  const chromeOpacityLabel = t('settings.windowMaterial.chromeOpacity', 'Sidebar opacity')
  const selectedMaterial = selectedWindowMaterial(settings, host)
  const chromeTranslucent = settings.windowChromeTranslucent !== false
  const chromeOpacity =
    normalizeWindowChromeOpacity(settings.windowChromeOpacity) ??
    settings.terminalBackgroundOpacity ??
    0.85

  return (
    <>
      <SettingsRow
        label={label}
        description={
          windowGlassNotice(settings, host, t) ??
          t(
            'settings.windowMaterial.description',
            'What shows behind translucent windows (chat, sidebars, and terminals). Requires restart.'
          )
        }
        control={
          <SettingsSegmentedControl<WindowMaterial>
            ariaLabel={label}
            value={selectedMaterial}
            options={selectable.map((material) => ({
              value: material,
              label: windowMaterialLabel(material, host, t),
              disabled: selectable.length === 1
            }))}
            onChange={(windowMaterial) => updateSettings({ windowMaterial })}
          />
        }
      />
      {host.platform === 'darwin' && selectedMaterial === 'blur' ? (
        <SettingsRow
          label={blurStyleLabel}
          description={t(
            'settings.windowMaterial.blurStyleDescription',
            'macOS vibrancy material preset. Applies live without restarting.'
          )}
          control={
            <Select
              value={resolveWindowBlurVibrancy(settings)}
              onValueChange={(value) => {
                const next = WINDOW_BLUR_VIBRANCIES.find((option) => option === value)
                if (next) {
                  updateSettings({ windowBlurVibrancy: next })
                }
              }}
            >
              <SelectTrigger size="sm" className="min-w-[160px]" aria-label={blurStyleLabel}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {WINDOW_BLUR_VIBRANCIES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {blurVibrancyLabel(option, t)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          }
        />
      ) : null}
      {selectedMaterial !== 'off' ? (
        <SettingsSwitchRow
          label={t('settings.windowMaterial.chromeTranslucent', 'Translucent sidebars & chrome')}
          description={t(
            'settings.windowMaterial.chromeTranslucentDescription',
            'Let the window material show through sidebars, titlebar, and tab strips.'
          )}
          checked={chromeTranslucent}
          onChange={(checked) => updateSettings({ windowChromeTranslucent: checked })}
        />
      ) : null}
      {selectedMaterial !== 'off' && chromeTranslucent ? (
        <SettingsRow
          label={chromeOpacityLabel}
          description={t(
            'settings.windowMaterial.chromeOpacityDescription',
            'Adjust how much the desktop blurs through sidebars and titlebar.'
          )}
          control={
            <AppearancePercentSlider
              value={Math.round(chromeOpacity * 100)}
              min={MIN_WINDOW_CHROME_OPACITY * 100}
              max={MAX_WINDOW_CHROME_OPACITY * 100}
              step={2}
              ariaLabel={chromeOpacityLabel}
              onPreview={(percent) =>
                document.documentElement.style.setProperty(
                  '--karas-window-chrome-opacity',
                  String(percent === null ? chromeOpacity : percent / 100)
                )
              }
              onCommit={(percent) => updateSettings({ windowChromeOpacity: percent / 100 })}
            />
          }
        />
      ) : null}
    </>
  )
}
