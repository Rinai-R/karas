import { useEffect, useRef, useState } from 'react'
import { RotateCw } from 'lucide-react'
import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  hasTranslucentWindowSurface,
  hostWindowMaterial,
  MAX_WINDOW_CHROME_OPACITY,
  MIN_WINDOW_CHROME_OPACITY,
  normalizeWindowChromeOpacity,
  resolveWindowBlurVibrancy,
  resolveWindowMaterial,
  selectableWindowMaterials,
  WINDOW_BLUR_VIBRANCIES,
  windowMaterialPreference,
  type WindowBlurVibrancy,
  type WindowMaterial,
  type WindowMaterialHost
} from '../../../../../shared/app-lifecycle/windows/window-material'
import { Button } from '../../ui/button'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../../ui/select'
import { Slider } from '../../ui/slider'
import { SettingsRow, SettingsSwitchRow } from '../form-controls/SettingsFormControls'
import { useMountedRef } from '@/hooks/useMountedRef'
import { readPrefersReducedTransparency } from '@/hooks/theme/use-reduce-visual-effects'
import {
  activeWindowMaterial,
  rendererWindowMaterialHost
} from '@/app-shell/appearance/window-material-runtime'
import { translate } from '@/i18n/i18n'
import { useTranslate, type Translate } from '@/i18n/use-translate'

type WindowMaterialSettingProps = {
  settings: GlobalSettings
  updateSettings: (updates: Partial<GlobalSettings>) => void
}

function blurVibrancyLabel(vibrancy: WindowBlurVibrancy, t: Translate = translate): string {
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
  t: Translate = translate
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

function windowMaterialHint(
  settings: GlobalSettings,
  host: WindowMaterialHost,
  t: Translate = translate
): string {
  const description = t(
    'settings.windowMaterial.description',
    'What shows behind translucent windows (chat, sidebars, and terminals). Requires restart.'
  )
  if (selectableWindowMaterials(host).length === 1) {
    return t(
      'settings.windowMaterial.windowsUnsupported',
      'Requires Windows 11 version 22H2 or later.'
    )
  }
  if (windowMaterialPreference(settings, host.platform) === 'off') {
    return description
  }
  if (settings.reduceVisualEffects === true || readPrefersReducedTransparency()) {
    return t(
      'settings.windowMaterial.reducedEffects',
      'Off while Reduce Visual Effects or the system Reduce Transparency setting is on.'
    )
  }
  if (!hasTranslucentWindowSurface(settings)) {
    return t(
      'settings.windowMaterial.needsOpacity',
      'Lower Window Background Opacity below 100% to see through the window.'
    )
  }
  return host.platform === 'linux'
    ? t(
        'settings.windowMaterial.linuxCompositor',
        'Your compositor decides whether to blur it. Requires restart.'
      )
    : description
}

function RestartBanner(): React.JSX.Element {
  const t = useTranslate()
  const [relaunching, setRelaunching] = useState(false)
  const mountedRef = useMountedRef()

  const relaunch = async (): Promise<void> => {
    if (relaunching) {
      return
    }
    setRelaunching(true)
    try {
      await window.api.app.relaunch()
    } catch {
      if (mountedRef.current) {
        setRelaunching(false)
      }
    }
  }

  return (
    <div className="flex items-center justify-between gap-3 rounded-md border border-yellow-500/50 bg-yellow-500/10 px-3 py-2.5">
      <div className="min-w-0 flex-1 space-y-0.5">
        <p className="text-sm font-medium text-yellow-700 dark:text-yellow-300">
          {t('auto.components.settings.TerminalWindowSection.c65bb9ce63', 'Restart required')}
        </p>
        <p className="text-xs text-muted-foreground">
          {t(
            'settings.windowMaterial.restartDescription',
            'Restart Karas to apply the window material change.'
          )}
        </p>
      </div>
      <Button
        size="sm"
        variant="default"
        className="shrink-0 gap-1.5"
        disabled={relaunching}
        onClick={() => void relaunch()}
      >
        <RotateCw className={`size-3 ${relaunching ? 'animate-spin' : ''}`} />
        {relaunching
          ? t('auto.components.settings.TerminalWindowSection.907131d741', 'Restarting…')
          : t('auto.components.settings.TerminalWindowSection.8abdab9f7c', 'Restart now')}
      </Button>
    </div>
  )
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
  // Why compare resolved values: opacity and Reduce Visual Effects also decide the material.
  const selectedMaterial = hostWindowMaterial(
    windowMaterialPreference(settings, host.platform),
    host
  )
  const restartPending =
    resolveWindowMaterial(settings, host, readPrefersReducedTransparency()) !==
    activeWindowMaterial()
  const blurVibrancy = resolveWindowBlurVibrancy(settings)
  const chromeTranslucent = settings.windowChromeTranslucent !== false
  const effectiveChromeOpacity =
    normalizeWindowChromeOpacity(settings.windowChromeOpacity) ??
    settings.terminalBackgroundOpacity ??
    0.85
  const [chromeOpacityDraft, setChromeOpacityDraft] = useState({
    saved: effectiveChromeOpacity,
    current: effectiveChromeOpacity
  })
  if (chromeOpacityDraft.saved !== effectiveChromeOpacity) {
    setChromeOpacityDraft({ saved: effectiveChromeOpacity, current: effectiveChromeOpacity })
  }
  const chromePreviewDirtyRef = useRef(false)
  const savedChromeOpacityRef = useRef(effectiveChromeOpacity)
  useEffect(() => {
    savedChromeOpacityRef.current = effectiveChromeOpacity
  }, [effectiveChromeOpacity])
  useEffect(() => {
    return () => {
      if (chromePreviewDirtyRef.current) {
        chromePreviewDirtyRef.current = false
        document.documentElement.style.setProperty(
          '--karas-window-chrome-opacity',
          String(savedChromeOpacityRef.current)
        )
      }
    }
  }, [])
  const rollbackChromePreview = (): void => {
    if (!chromePreviewDirtyRef.current) {
      return
    }
    chromePreviewDirtyRef.current = false
    setChromeOpacityDraft({ saved: effectiveChromeOpacity, current: effectiveChromeOpacity })
    document.documentElement.style.setProperty(
      '--karas-window-chrome-opacity',
      String(effectiveChromeOpacity)
    )
  }

  return (
    <>
      <SettingsRow
        label={label}
        description={windowMaterialHint(settings, host, t)}
        control={
          <Select
            value={selectedMaterial}
            disabled={selectable.length === 1}
            onValueChange={(value) => {
              const material = selectable.find((option) => option === value)
              if (material) {
                updateSettings({ windowMaterial: material })
              }
            }}
          >
            <SelectTrigger size="sm" className="min-w-[160px]" aria-label={label}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {selectable.map((material) => (
                <SelectItem key={material} value={material}>
                  {windowMaterialLabel(material, host, t)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        }
      />
      {host.platform === 'darwin' && selectedMaterial === 'blur' ? (
        <SettingsRow
          label={t('settings.windowMaterial.blurStyle', 'Blur style')}
          description={t(
            'settings.windowMaterial.blurStyleDescription',
            'macOS vibrancy material preset. Applies live without restarting.'
          )}
          control={
            <Select
              value={blurVibrancy}
              onValueChange={(value) => {
                const next = WINDOW_BLUR_VIBRANCIES.find((option) => option === value)
                if (next) {
                  updateSettings({ windowBlurVibrancy: next })
                }
              }}
            >
              <SelectTrigger
                size="sm"
                className="min-w-[160px]"
                aria-label={t('settings.windowMaterial.blurStyle', 'Blur style')}
              >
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
        <>
          <SettingsSwitchRow
            label={t('settings.windowMaterial.chromeTranslucent', 'Translucent sidebars & chrome')}
            description={t(
              'settings.windowMaterial.chromeTranslucentDescription',
              'Let the window material show through sidebars, titlebar, and tab strips.'
            )}
            checked={chromeTranslucent}
            onChange={(checked) => updateSettings({ windowChromeTranslucent: checked })}
          />
          {chromeTranslucent ? (
            <SettingsRow
              label={t('settings.windowMaterial.chromeOpacity', 'Sidebar opacity')}
              description={t(
                'settings.windowMaterial.chromeOpacityDescription',
                'Adjust how much the desktop blurs through sidebars and titlebar.'
              )}
              control={
                <div className="flex items-center gap-3">
                  <Slider
                    className="w-32"
                    min={MIN_WINDOW_CHROME_OPACITY}
                    max={MAX_WINDOW_CHROME_OPACITY}
                    step={0.02}
                    value={[chromeOpacityDraft.current]}
                    onValueChange={([value]) => {
                      if (typeof value === 'number') {
                        chromePreviewDirtyRef.current = true
                        setChromeOpacityDraft({ saved: effectiveChromeOpacity, current: value })
                        document.documentElement.style.setProperty(
                          '--karas-window-chrome-opacity',
                          String(value)
                        )
                      }
                    }}
                    onValueCommit={([value]) => {
                      if (typeof value === 'number') {
                        chromePreviewDirtyRef.current = false
                        const normalized = normalizeWindowChromeOpacity(value) ?? value
                        setChromeOpacityDraft({ saved: normalized, current: normalized })
                        updateSettings({ windowChromeOpacity: normalized })
                      }
                    }}
                    onPointerCancel={rollbackChromePreview}
                    onBlur={rollbackChromePreview}
                  />
                  <span className="w-10 text-right font-mono text-xs tabular-nums text-muted-foreground">
                    {Math.round(chromeOpacityDraft.current * 100)}%
                  </span>
                </div>
              }
            />
          ) : null}
        </>
      ) : null}
      {restartPending ? <RestartBanner /> : null}
    </>
  )
}
