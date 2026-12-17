import { ipcMain } from 'electron'
import { isWindowBlurVibrancy } from '../../shared/app-lifecycle/windows/window-material'
import { resolveSenderWindow } from '../window/app-window-routing'
import {
  setWindowBlurVibrancy,
  setWindowMaterialSuppressed
} from '../window/presentation/window-material-suppression'
import { isFullTrustUIRenderer } from './ui'

export function registerWindowMaterialIpc(): void {
  ipcMain.handle('app:setWindowMaterialSuppressed', (event, suppressed: unknown) => {
    const window = isFullTrustUIRenderer(event.sender) ? resolveSenderWindow(event.sender) : null
    if (window && typeof suppressed === 'boolean') {
      setWindowMaterialSuppressed(window, suppressed)
    }
  })

  ipcMain.handle('app:setWindowBlurVibrancy', (event, vibrancy: unknown) => {
    const window = isFullTrustUIRenderer(event.sender) ? resolveSenderWindow(event.sender) : null
    if (window && isWindowBlurVibrancy(vibrancy)) {
      setWindowBlurVibrancy(window, vibrancy)
    }
  })
}
