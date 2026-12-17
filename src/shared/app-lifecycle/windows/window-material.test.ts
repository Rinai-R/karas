import { describe, expect, it } from 'vitest'
import { resolveWindowMaterial, sanitizeWindowMaterialUpdates } from './window-material'

const MAC_HOST = { platform: 'darwin' as const, osRelease: '24.0.0' }

describe('resolveWindowMaterial', () => {
  it('activates blur when terminalBackgroundOpacity is 1 but sidebar/chrome opacity is below 1', () => {
    expect(
      resolveWindowMaterial(
        {
          windowMaterial: 'blur',
          terminalBackgroundOpacity: 1,
          windowChromeTranslucent: true,
          windowChromeOpacity: 0.75
        },
        MAC_HOST,
        false
      )
    ).toBe('blur')
  })

  it('keeps material off when chrome translucency is disabled and terminalBackgroundOpacity is 1', () => {
    expect(
      resolveWindowMaterial(
        {
          windowMaterial: 'blur',
          terminalBackgroundOpacity: 1,
          windowChromeTranslucent: false,
          windowChromeOpacity: 0.75
        },
        MAC_HOST,
        false
      )
    ).toBe('off')
  })

  it('returns off when reduceVisualEffects or prefersReducedTransparency is active', () => {
    expect(
      resolveWindowMaterial(
        {
          windowMaterial: 'blur',
          terminalBackgroundOpacity: 0.8,
          windowChromeOpacity: 0.75,
          reduceVisualEffects: true
        },
        MAC_HOST,
        false
      )
    ).toBe('off')
    expect(
      resolveWindowMaterial(
        {
          windowMaterial: 'blur',
          terminalBackgroundOpacity: 0.8,
          windowChromeOpacity: 0.75
        },
        MAC_HOST,
        true
      )
    ).toBe('off')
  })
})

describe('sanitizeWindowMaterialUpdates', () => {
  it('sanitizes invalid windowBlurVibrancy, windowChromeTranslucent, and clamps windowChromeOpacity', () => {
    expect(
      sanitizeWindowMaterialUpdates({
        windowMaterial: 'blur',
        // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: tests untrusted runtime persistence boundary input
        windowBlurVibrancy: 'invalid-material' as 'sidebar',
        windowChromeTranslucent: false,
        windowChromeOpacity: 0.1
      })
    ).toEqual({
      windowBackgroundBlur: true,
      windowBlurVibrancy: 'under-window',
      windowChromeTranslucent: false,
      windowChromeOpacity: 0.3
    })
  })
})
