import type { BrowserWindowConstructorOptions } from 'electron'
import {
  DEFAULT_WINDOW_BLUR_VIBRANCY,
  type WindowBlurVibrancy,
  type WindowMaterial
} from '../../../shared/app-lifecycle/windows/window-material'

type WindowMaterialOptions = Pick<
  BrowserWindowConstructorOptions,
  'backgroundColor' | 'transparent' | 'vibrancy' | 'visualEffectState' | 'backgroundMaterial'
>

const CLEAR = '#00000000'

export const MAC_BLUR_VIBRANCY: WindowBlurVibrancy = DEFAULT_WINDOW_BLUR_VIBRANCY

/** Creation-time window options; any opaque fill would paint over the material (#8797). */
export function windowMaterialOptions(
  material: WindowMaterial,
  platform: NodeJS.Platform,
  opaqueBackground: string,
  blurVibrancy: WindowBlurVibrancy = MAC_BLUR_VIBRANCY
): WindowMaterialOptions {
  if (material === 'off') {
    return { backgroundColor: opaqueBackground }
  }
  if (platform === 'darwin') {
    // Why no `transparent` with vibrancy: it suppresses the effect view and forces full-window alpha compositing (#8482).
    // Why active: the default follows focus and turns into a flat gray fill whenever Orca is unfocused.
    return material === 'blur'
      ? { backgroundColor: CLEAR, vibrancy: blurVibrancy, visualEffectState: 'active' }
      : { backgroundColor: CLEAR, transparent: true }
  }
  if (platform === 'win32') {
    return { backgroundColor: CLEAR, backgroundMaterial: 'acrylic' }
  }
  // Linux compositors (KWin, Mutter, Hyprland, picom) blend alpha windows and apply their own blur rules.
  return { backgroundColor: CLEAR, transparent: true }
}
