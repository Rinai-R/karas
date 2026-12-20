import { EventEmitter } from 'node:events'
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { BrowserWindow } from 'electron'
import { expect, it, vi } from 'vitest'
import { RateLimitService } from '../../rate-limits/service/rate-limit-service'
import { installMainWindowCloseLifecycle } from '../../window/main-window/main-window-close-lifecycle'
import { mainProcessState } from '../main-process-state'
import { abortMainProcessQuit, installMainProcessQuitHandlers } from './main-process-quit'
import { flushPendingDevRelaunchRequest } from './relaunch-without-no-new-privs'

const electron = await vi.hoisted(async () => {
  const { EventEmitter } = await import('node:events')
  return { app: new EventEmitter(), ipcMain: new EventEmitter() }
})

vi.mock('electron', () => ({
  app: electron.app,
  ipcMain: Object.assign(electron.ipcMain, { handle: vi.fn(), removeHandler: vi.fn() }),
  Menu: {},
  Notification: class {}
}))
vi.mock('../main-process-state', () => ({
  mainProcessState: { isQuitting: false, core: {}, expectedRendererReload: { clear: vi.fn() } }
}))
vi.mock('../cloud-startup/cloud-lifecycle', () => ({
  fenceMainProcessCloudOnQuit: vi.fn()
}))
vi.mock('../../orca-profiles/cloud-session/profile-cloud-session-owner', () => ({
  flushUnsavedCloudSessions: vi.fn()
}))
vi.mock('../../browser/guest-lifecycle/manager/browser-manager', () => ({ browserManager: {} }))
vi.mock('../../ipc/browser/desktop-browser-bridge-reconcile', () => ({
  disposeDesktopBrowserBridgeControl: vi.fn()
}))
vi.mock('../../tray/system-tray', () => ({ destroySystemTray: vi.fn() }))
vi.mock('../../tray/mac-menu-bar-tray', () => ({ waitForMacMenuBarRetirement: vi.fn() }))
vi.mock('../../dock/unread-badge', () => ({
  setUnreadDockBadgeCount: vi.fn(),
  disposeUnreadDockBadge: vi.fn()
}))
vi.mock('../../macos-permissions/macos-tcc-prompt-notice', () => ({ stopTccPromptNotice: vi.fn() }))
vi.mock('../configure-process', () => ({ isDevParentShutdownRequested: () => false }))
vi.mock('../../minimax/minimax-cookie-store', () => ({
  hasMiniMaxSessionCookie: async () => false
}))
vi.mock('../../minimax/minimax-api-key-store', () => ({ hasMiniMaxApiKey: async () => false }))
vi.mock('../../zcode/zcode-plan-api-key-store', () => ({ hasZcodePlanApiKey: async () => false }))
vi.mock('../../deepseek/deepseek-api-key-store', () => ({ hasDeepSeekApiKey: async () => false }))

it('keeps publishing usage after a quit is cancelled', async () => {
  const webContents = Object.assign(new EventEmitter(), { id: 7, send: vi.fn() })
  const window = Object.assign(new EventEmitter(), { webContents, isDestroyed: () => false })
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: both handlers use only the window members above.
  const mainWindow = window as unknown as BrowserWindow
  const usage = new RateLimitService()
  usage.attach(mainWindow)
  mainProcessState.core.rateLimits = usage
  installMainProcessQuitHandlers()
  const lifecycle = installMainWindowCloseLifecycle({
    mainWindow,
    rendererWebContentsId: webContents.id,
    nativeSettings: null,
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the close path reads only this member.
    focus: { isRendererProcessGone: () => false } as never,
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the close path calls only these members.
    state: { freezeBoundsOnQuit: vi.fn(), resumeBoundsPersistence: vi.fn() } as never,
    opts: {
      getIsQuitting: () => mainProcessState.isQuitting,
      onQuitAborted: () => {
        mainProcessState.isQuitting = false
      }
    }
  })
  try {
    electron.app.emit('before-quit', { defaultPrevented: false })
    window.emit('close', { preventDefault: vi.fn() })
    const [, request] = webContents.send.mock.calls.find(
      ([channel]) => channel === 'window:close-requested'
    )!
    expect(request.isQuitting).toBe(true)
    const event = { sender: webContents }
    electron.ipcMain.emit('window:close-request-received', event, request.requestId)
    electron.ipcMain.emit('window:close-cancelled', event)
    expect(mainProcessState.isQuitting).toBe(false)

    usage.invalidateDeepSeekCredentialState()
    await vi.waitFor(() =>
      expect(webContents.send).toHaveBeenCalledWith('rateLimits:update', expect.anything())
    )
  } finally {
    lifecycle.dispose()
    usage.stop()
  }
})

it('clears any pending dev relaunch request file when quit is aborted', async () => {
  const scratch = mkdtempSync(join(tmpdir(), 'karas-abort-quit-relaunch-'))
  const requestPath = join(scratch, 'dev-relaunch.json')
  writeFileSync(requestPath, '{"version":1,"args":null}')
  vi.stubEnv('KARAS_DEV_RELAUNCH_REQUEST_PATH', requestPath)
  try {
    abortMainProcessQuit()
    await flushPendingDevRelaunchRequest()
    expect(existsSync(requestPath)).toBe(false)
  } finally {
    vi.unstubAllEnvs()
    rmSync(scratch, { recursive: true, force: true })
  }
})
