// @vitest-environment happy-dom

import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { ActiveSettingsSectionProvider } from '../section-layout/SettingsSection'
import { renderServersSettingsSection } from './settings-remote-security-section-renderers'
import type { SettingsRenderContext } from './settings-render-context'

const revoke = vi.hoisted(() => vi.fn())
vi.mock('../developer-permissions/DeveloperPermissionsPane', () => ({
  DeveloperPermissionsPane: () => null
}))
vi.mock('../privacy/PrivacyPane', () => ({ PrivacyPane: () => null }))
vi.mock('../runtime-environments/catalog/RuntimeEnvironmentsPane', () => ({
  RuntimeEnvironmentsPane: () => (
    <button onClick={() => revoke('server', 'server-id')}>Forget example.test</button>
  )
}))
vi.mock('../ssh/SshPane', () => ({
  SshPane: () => <button onClick={() => revoke('ssh', 'ssh-id')}>Remove example.test</button>
}))
vi.mock('../runtime-environments/pairing/runtime-share-computer-section', () => ({
  RuntimeShareComputerSection: () => <button>Share this computer</button>
}))
vi.mock('../mobile/pairing/RemoteMobilePairingPane', () => ({
  RemoteMobilePairingPane: ({ environmentId }: { environmentId: string }) => (
    <button onClick={() => revoke('mobile', environmentId)}>Revoke phone</button>
  )
}))
vi.mock('../mobile/MobilePane', () => ({ MobilePane: () => <button>Pair local phone</button> }))
vi.mock('@/app-shell/chrome/desktop-window-chrome', async (load) => ({
  ...(await load<object>()),
  isPairedWebClientWindow: () => false
}))

afterEach(() => {
  cleanup()
  revoke.mockClear()
})

function show(web: boolean, available = true) {
  const context = {
    model: {
      showDesktopOnlySettings: !web,
      isWebClient: web,
      settings: { activeRuntimeEnvironmentId: 'server-id' },
      runtimeEnvironments: [
        { id: 'server-id', name: 'example.test' },
        { id: 'other-id', name: 'example.test' }
      ],
      settingsHostScope: { target: { kind: 'environment', environmentId: 'other-id' }, available }
    },
    navigation: { getSectionSearchEntries: () => [] },
    view: { isSectionMounted: (id: string) => id === 'servers' }
  }
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: only the fields used by the remote section are populated.
  const page = context as unknown as SettingsRenderContext
  return render(
    <ActiveSettingsSectionProvider value="servers">
      {renderServersSettingsSection(page)}
    </ActiveSettingsSectionProvider>
  )
}

it('keeps the explicitly selected mobile authority separate from same-name SSH and default server rows', () => {
  show(false)
  expect(screen.getAllByRole('heading', { level: 3 }).map((h) => h.textContent)).toEqual([
    'Control other devices',
    'Allow other devices to control this device'
  ])
  expect(screen.getByText('Share this computer')).toBeTruthy()
  fireEvent.click(screen.getByText('Revoke phone'))
  expect(revoke).toHaveBeenCalledExactlyOnceWith('mobile', 'other-id')
  expect(screen.queryByText('Pair local phone')).toBeNull()
})

it('does not fall back to local phone pairing when the selected remote host disappears', () => {
  show(false, false)
  expect(screen.getByText('Share this computer')).toBeTruthy()
  expect(screen.queryByText('Revoke phone')).toBeNull()
  expect(screen.queryByText('Pair local phone')).toBeNull()
})

it('limits the web page to remote server access', () => {
  show(true)
  expect(screen.getByText('Forget example.test')).toBeTruthy()
  expect(screen.queryByText('Remove example.test')).toBeNull()
  expect(screen.queryByText('Share this computer')).toBeNull()
  expect(screen.queryByText('Revoke phone')).toBeNull()
})
