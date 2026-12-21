// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import { AppearanceWindowGlassSection } from './AppearanceWindowGlassSection'

vi.mock('./WindowMaterialSetting', () => ({ WindowMaterialSetting: () => null }))
vi.mock('./ReduceVisualEffectsSetting', () => ({ ReduceVisualEffectsSetting: () => null }))
vi.mock('../../ui/slider', () => ({
  Slider: (props: {
    onValueChange: (values: number[]) => void
    onValueCommit: (values: number[]) => void
    onPointerCancel: () => void
    onBlur: () => void
  }) => (
    <button
      onPointerDown={() => props.onValueChange([0.55])}
      onPointerUp={() => props.onValueCommit([0.55])}
      onPointerCancel={props.onPointerCancel}
      onBlur={props.onBlur}
    >
      Opacity
    </button>
  )
}))
const root = document.documentElement
const opacity = '--karas-window-surface-opacity'
afterEach(() => {
  cleanup()
  root.style.removeProperty(opacity)
  root.removeAttribute('data-stock-material')
  root.removeAttribute('data-opacity-preview')
})
it.each(['blur', 'cancel', 'unmount', 'commit'])(
  'previews over the stock canvas until %s',
  (end) => {
    root.setAttribute('data-stock-material', '')
    root.style.setProperty(opacity, '0.92')
    const updateSettings = vi.fn()
    const view = render(
      <AppearanceWindowGlassSection
        settings={{ ...getDefaultSettings('/Users/test'), terminalBackgroundOpacity: 0.92 }}
        updateSettings={updateSettings}
      />
    )
    const slider = screen.getByText('Opacity')
    fireEvent.pointerDown(slider)
    expect(root.style.getPropertyValue(opacity)).toBe('0.55')
    expect(root.matches('[data-stock-material]:not([data-opacity-preview])')).toBe(false)
    if (end === 'commit') {
      fireEvent.pointerUp(slider)
    }
    if (end === 'unmount') {
      view.unmount()
    }
    if (end === 'blur') {
      fireEvent.blur(slider)
    }
    if (end === 'cancel') {
      fireEvent.pointerCancel(slider)
    }
    expect(root.hasAttribute('data-opacity-preview')).toBe(false)
    if (end === 'commit') {
      expect(updateSettings).toHaveBeenCalledWith({ terminalBackgroundOpacity: 0.55 })
    } else {
      expect(updateSettings).not.toHaveBeenCalled()
      expect(root.style.getPropertyValue(opacity)).toBe('0.92')
      expect(root.hasAttribute('data-stock-material')).toBe(true)
    }
  }
)
