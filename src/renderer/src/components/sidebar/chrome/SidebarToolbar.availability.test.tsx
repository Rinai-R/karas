// @vitest-environment happy-dom

import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { useAppStore } from '@/store'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import SidebarToolbar from './SidebarToolbar'

beforeEach(() => {
  vi.useFakeTimers()
  window.localStorage.clear()
  vi.spyOn(document, 'hasFocus').mockReturnValue(true)
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible')
})

afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.restoreAllMocks()
  useAppStore.setState(useAppStore.getInitialState(), true)
})

function renderToolbar(options: { appRail: boolean; boardAvailable: boolean }): HTMLElement {
  useAppStore.setState({
    settings: { ...getDefaultSettings('/home/test'), experimentalAppRail: options.appRail },
    sidebarOpen: true,
    // Eligible for the one-time "moved" hint, so a new profile proves it never sees it.
    persistedUIReady: true,
    featureInteractions: { 'workspace-board': { firstInteractedAt: 1, interactionCount: 1 } },
    workspaceBoardUsedBeforeLaunch: true
  })
  const { container } = render(
    <TooltipProvider>
      <SidebarToolbar
        workspaceBoardAvailable={options.boardAvailable}
        workspaceBoardOpen={false}
        onWorkspaceBoardToggle={() => {}}
      />
    </TooltipProvider>
  )
  act(() => {
    vi.advanceTimersByTime(0)
  })
  return container
}

const boardButton = (): HTMLElement | null =>
  screen.queryByRole('button', { name: 'Workspace board' })
const revealButton = (): HTMLElement | null =>
  screen.queryByRole('button', { name: /^Reveal current/ })

it('keeps Reveal current and the board in the footer for an existing profile without the rail', () => {
  renderToolbar({ appRail: false, boardAvailable: true })
  expect(revealButton()).not.toBeNull()
  expect(boardButton()).not.toBeNull()
})

it('names the local device even when another host has a label and the local name is cleared', () => {
  renderToolbar({ appRail: false, boardAvailable: false })
  for (const [label, expected] of [
    ['  Studio  ', 'Studio'],
    ['   ', 'This computer']
  ] as const) {
    act(() => {
      useAppStore.setState({
        settings: {
          ...getDefaultSettings('/home/test'),
          hostSettingOverrides: {
            local: { displayLabel: label },
            'ssh:lab': { displayLabel: 'Lab' }
          }
        }
      })
    })
    const device = screen.getByRole('button', { name: `${expected} · Account and help` })
    expect(device.textContent).toBe(expected)
  }
})

it('keeps the signed-in account and help accessible alongside host and mobile actions', async () => {
  useAppStore.setState({
    orcaProfileAuthStatus: {
      activeProfileId: 'test',
      configured: true,
      state: 'connected',
      persistence: 'encrypted',
      cloud: {
        cloudProfileId: 'profile',
        userId: 'user',
        displayName: 'Alex',
        email: 'alex@example.com',
        linkedAt: 1
      }
    }
  })
  renderToolbar({ appRail: false, boardAvailable: false })
  vi.useRealTimers()
  fireEvent.keyDown(screen.getByRole('button', { name: /Account and help/ }), { key: 'Enter' })
  await screen.findByRole('menuitem', { name: 'Keyboard Shortcuts' })
  expect(screen.getByText('alex@example.com')).toBeTruthy()
  for (const name of ['Manage hosts', 'Mobile connection', 'Sign out', /Settings/]) {
    expect(screen.getByRole('menuitem', { name })).toBeTruthy()
  }
})

it('drops the board and its moved hint for a new profile', () => {
  renderToolbar({ appRail: false, boardAvailable: false })
  expect(revealButton()).not.toBeNull()
  expect(boardButton()).toBeNull()
  expect(document.querySelector('[data-workspace-board-moved-hint]')).toBeNull()
})

it.each([true, false])(
  'keeps device, account, help and settings available in one column (rail: %s)',
  (appRail) => {
    renderToolbar({ appRail, boardAvailable: true })
    expect(screen.getByRole('button', { name: /Account and help/ })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Settings' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /notifications|activity/i })).toBeNull()
  }
)
