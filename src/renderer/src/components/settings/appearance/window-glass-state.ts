import type { GlobalSettings } from '../../../../../shared/settings/global-settings-types'
import {
  hasTranslucentWindowSurface,
  hostWindowMaterial,
  selectableWindowMaterials,
  windowMaterialPreference,
  type WindowMaterial,
  type WindowMaterialHost
} from '../../../../../shared/app-lifecycle/windows/window-material'
import { readPrefersReducedTransparency } from '@/hooks/theme/use-reduce-visual-effects'
import type { Translate } from '@/i18n/use-translate'

export function selectedWindowMaterial(
  settings: GlobalSettings,
  host: WindowMaterialHost
): WindowMaterial {
  return hostWindowMaterial(windowMaterialPreference(settings, host.platform), host)
}

/** The closest this host gets to frosted glass, or null when it can only draw an opaque window. */
export function glassWindowMaterial(host: WindowMaterialHost): WindowMaterial | null {
  const selectable = selectableWindowMaterials(host)
  return selectable.includes('blur')
    ? 'blur'
    : selectable.includes('translucent')
      ? 'translucent'
      : null
}

/** Why the chosen material is not showing as picked, or null when it is. */
export function windowGlassNotice(
  settings: GlobalSettings,
  host: WindowMaterialHost,
  t: Translate
): string | null {
  if (glassWindowMaterial(host) === null) {
    return t(
      'settings.windowMaterial.windowsUnsupported',
      'Requires Windows 11 version 22H2 or later.'
    )
  }
  if (windowMaterialPreference(settings, host.platform) === 'off') {
    return null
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
    : null
}
