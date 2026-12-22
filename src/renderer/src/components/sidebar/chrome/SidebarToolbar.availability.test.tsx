// @vitest-environment happy-dom

import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { useAppStore } from '@/store'
import { getDefaultSettings } from '../../../../../shared/orca-profiles/constants'
import SidebarToolbar from './SidebarToolbar'

afterEach(() => {
  cleanup()
  useAppStore.setState(useAppStore.getInitialState(), true)
})

function renderToolbar(): void {
  useAppStore.setState({
    settings: getDefaultSettings('/home/test'),
    sidebarOpen: true,
    persistedUIReady: true
  })
  render(
    <TooltipProvider>
      <SidebarToolbar />
    </TooltipProvider>
  )
}

it('names the local device even when another host has a label and the local name is cleared', () => {
  renderToolbar()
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
  renderToolbar()
  fireEvent.keyDown(screen.getByRole('button', { name: /Account and help/ }), { key: 'Enter' })
  await screen.findByRole('menuitem', { name: 'Keyboard Shortcuts' })
  expect(screen.getByText('alex@example.com')).toBeTruthy()
  for (const name of ['Manage hosts', 'Mobile connection', 'Sign out', /Settings/]) {
    expect(screen.getByRole('menuitem', { name })).toBeTruthy()
  }
})
