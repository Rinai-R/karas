import type { BrowserWindow } from 'electron'
import type {
  WindowBlurVibrancy,
  WindowMaterial
} from '../../../shared/app-lifecycle/windows/window-material'
import { MAC_BLUR_VIBRANCY } from './window-material-options'

const createdMaterials = new WeakMap<BrowserWindow, WindowMaterial>()
const activeVibrancies = new WeakMap<BrowserWindow, WindowBlurVibrancy>()
const suppressedWindows = new WeakMap<BrowserWindow, boolean>()

export function rememberWindowMaterial(
  window: BrowserWindow,
  material: WindowMaterial,
  blurVibrancy: WindowBlurVibrancy = MAC_BLUR_VIBRANCY
): void {
  createdMaterials.set(window, material)
  activeVibrancies.set(window, blurVibrancy)
}

/** Drops macOS vibrancy while an opaque theme image covers it (#8482); `transparent` and Windows acrylic stay. */
export function setWindowMaterialSuppressed(window: BrowserWindow, suppressed: boolean): void {
  suppressedWindows.set(window, suppressed)
  if (
    process.platform === 'darwin' &&
    createdMaterials.get(window) === 'blur' &&
    !window.isDestroyed()
  ) {
    window.setVibrancy(suppressed ? null : (activeVibrancies.get(window) ?? MAC_BLUR_VIBRANCY))
  }
}

/** Updates macOS NSVisualEffectMaterial live on an already-blurred window without requiring a restart. */
export function setWindowBlurVibrancy(window: BrowserWindow, vibrancy: WindowBlurVibrancy): void {
  activeVibrancies.set(window, vibrancy)
  if (
    process.platform === 'darwin' &&
    createdMaterials.get(window) === 'blur' &&
    suppressedWindows.get(window) !== true &&
    !window.isDestroyed()
  ) {
    window.setVibrancy(vibrancy)
  }
}
