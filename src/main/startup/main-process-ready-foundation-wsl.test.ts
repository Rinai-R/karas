// @karas-isolated-worker The SSH startup check needs a cold CommonJS cache.
import { createRequire } from 'node:module'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { loadSsh2 } from '../ssh/authentication/ssh2-module-load'

// Stops the foundation right after the mapped drive load, so nothing past it runs.
const STOP = new Error('stop after the mapped drive load')
const fixture = vi.hoisted(() => ({
  state: { isServeMode: false, devInstanceIdentity: { appName: 'Karas', appUserModelId: 'karas' } },
  loadWslMappedDriveStartup: vi.fn()
}))

vi.mock('electron', () => ({
  app: {
    on: vi.fn(),
    setName: vi.fn(),
    setAppUserModelId: vi.fn(),
    isPackaged: false,
    getVersion: () => '1.0.0',
    commandLine: { hasSwitch: () => false },
    dock: { setBadge: vi.fn() }
  },
  session: { defaultSession: {} }
}))
vi.mock('./main-process-state', () => ({ mainProcessState: fixture.state }))
// Avoid loading the browser and agent runtimes for checks that stop before network setup.
vi.mock('../agent-hooks/server/agent-hook-server', () => ({}))
vi.mock('../browser/guest-lifecycle/manager/browser-manager', () => ({}))
vi.mock('../browser/guest-lifecycle/prompts/browser-http-auth-prompt', () => ({}))
vi.mock('../browser/sessions/browser-session-startup', () => ({}))
vi.mock('./native-setting-subscriptions', () => ({}))
vi.mock('./wsl-move-startup-probe', () => ({}))
vi.mock('../wsl/filesystem/wsl-mapped-drive-startup', () => ({
  loadWslMappedDriveStartup: fixture.loadWslMappedDriveStartup
}))
vi.mock('../wsl/host-lifecycle/wsl-host-gate', () => ({
  wslHostsGateOpen: () => false,
  wslHostsServing: () => false
}))
vi.mock('../orca-profiles/profile-index-store', () => ({
  ensureActiveOrcaProfile: () => ({ profile: { id: 'profile' }, profileDirectory: '/profile' })
}))
vi.mock('../orca-profiles/cloud-auth/initialize-team-capabilities', () => ({
  initializeTeamCapabilities: async () => {}
}))
vi.mock('../orca-profiles/profile-storage-paths', () => ({
  getProfileUserDataPath: () => '/profile-data'
}))
vi.mock('../browser/client-hosts/lifecycle/browser-client-host-id', () => ({
  initializeBrowserClientHostId: () => {}
}))
vi.mock('../../shared/app-lifecycle/app-environment', () => ({
  getAppEnvironment: () => ({ getPath: () => '/user-data' })
}))
vi.mock('../persistence/loading-store/user-data-path', () => ({
  getCanonicalUserDataPath: () => '/user-data'
}))
vi.mock('../hang-watchdog/previous-hang-detection', () => ({
  preservePreviousHangDetection: () => {}
}))
vi.mock('../hang-watchdog/main-thread-hang-watchdog', () => ({
  installMainThreadHangWatchdog: () => null
}))
vi.mock('../persistence/moving-wsl-projects/desktop-state/wsl-moved-chat-record-startup', () => ({
  loadWslMoveFenceAndMovedChats: async () => {}
}))
vi.mock('../persistence/profile-state/startup/profile-state-startup-authority', () => ({
  createProfileStateStoreForStartup: async () => ({
    store: { getSshTargets: () => [{ id: 'saved-target' }] }
  })
}))
const afterProfile = new Error('stop before network setup')
vi.mock('../node-runtime/node-dist-mirror-setting', () => ({
  setNodeDistMirrorSettingReader: () => {
    throw afterProfile
  }
}))
vi.mock('../network/electron-proxy-request-guard', () => ({
  installElectronProxyRequestGuard: () => {}
}))
vi.mock('../menu/macos-menu-dead-key', () => ({ configureMacMenuDeadKeyGuard: () => {} }))
vi.mock('../window/activation/foreground-activation-policy', () => ({
  applyBackgroundActivationPolicy: () => {},
  isBackgroundLaunch: () => true
}))
vi.mock('./gpu-recovery/gpu-lifecycle', () => ({ updateGpuAccelerationAboutPanel: () => {} }))
vi.mock('./diagnostics/startup-diagnostics', () => ({ logStartupMilestone: () => {} }))
vi.mock('../host/serve-keychain-guard', () => ({
  withholdUnreachableKeychainForServe: async () => {}
}))

import { initializeReadyFoundation } from './main-process-ready-foundation'

it('loads ssh2 on desktop demand even before the first window opens', async () => {
  fixture.state.isServeMode = false
  fixture.loadWslMappedDriveStartup.mockResolvedValue(async () => {})
  const localRequire = createRequire(import.meta.url)
  const ssh2 = localRequire.resolve('ssh2')
  await expect(initializeReadyFoundation()).rejects.toBe(afterProfile)
  await vi.dynamicImportSettled()
  expect(ssh2 in localRequire.cache).toBe(false)
  expect(typeof loadSsh2().Client).toBe('function')
})

describe('the ready foundation’s WSL mapped drive load', () => {
  beforeEach(() => {
    fixture.loadWslMappedDriveStartup.mockReset().mockRejectedValue(STOP)
  })

  // The bridge offline rollout is decided there only for a desktop main that isn't serving; a
  // missing flag reads as a backend or karasd core, which never decides it.
  it.each([false, true])('tells it whether this launch serves (serve: %s)', async (serve) => {
    fixture.state.isServeMode = serve
    await expect(initializeReadyFoundation()).rejects.toBe(STOP)
    expect(fixture.loadWslMappedDriveStartup).toHaveBeenCalledWith('/user-data', serve)
  })
})
