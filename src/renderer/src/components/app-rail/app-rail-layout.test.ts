import { describe, expect, it } from 'vitest'
import { selectLeftColumnWidth } from './app-rail-layout'

type LayoutState = Parameters<typeof selectLeftColumnWidth>[0]

function state(overrides: Partial<LayoutState> = {}): LayoutState {
  return {
    activeView: 'terminal',
    sidebarOpen: true,
    sidebarWidth: 380,
    settings: { experimentalAppRail: false, appRailAutoHide: false },
    ...overrides
  }
}

describe('selectLeftColumnWidth', () => {
  it('is the open workspace list alone with the rail off', () => {
    expect(selectLeftColumnWidth(state())).toBe(380)
    expect(selectLeftColumnWidth(state({ sidebarOpen: false }))).toBe(0)
  })

  it('uses one column on workspaces and tool pages, retaining the compact rail on collapse', () => {
    const settings = { experimentalAppRail: true, appRailAutoHide: false }
    expect(selectLeftColumnWidth(state({ settings }))).toBe(380)
    expect(selectLeftColumnWidth(state({ settings, activeView: 'automations' }))).toBe(40)
    expect(selectLeftColumnWidth(state({ settings, sidebarOpen: false }))).toBe(40)
    expect(
      selectLeftColumnWidth(
        state({ settings: { ...settings, appRailAutoHide: true }, sidebarOpen: false })
      )
    ).toBe(0)
    expect(selectLeftColumnWidth(state({ settings, activeView: 'settings' }))).toBe(0)
  })
})
