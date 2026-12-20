import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { pathToFileURL } from 'node:url'
import type { BrowserWindow } from 'electron'
import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from 'vitest'

const mocks = vi.hoisted(() => ({
  isPackaged: false,
  shouldUseDarkColors: true,
  staticHtmlDir: '',
  installHangStackPolicy: vi.fn(),
  recordBreadcrumb: vi.fn()
}))

vi.mock('electron', () => ({
  app: {
    get isPackaged() {
      return mocks.isPackaged
    }
  },
  BrowserWindow: class {},
  nativeTheme: {
    get shouldUseDarkColors() {
      return mocks.shouldUseDarkColors
    }
  },
  powerMonitor: { on: vi.fn(), removeListener: vi.fn() },
  screen: { getPrimaryDisplay: () => ({ workAreaSize: { width: 1200, height: 800 } }) }
}))

vi.mock('./desktop-bundle-paths', () => ({
  desktopPreloadPath: () => join(mocks.staticHtmlDir, 'preload', 'index.js'),
  desktopRendererHtmlPath: (fileName: string) => join(mocks.staticHtmlDir, 'renderer', fileName)
}))

vi.mock('../hang-watchdog/renderer-hang-stack-policy', () => ({
  installRendererHangStackPolicy: mocks.installHangStackPolicy
}))

vi.mock('../crash-reporting/breadcrumbs/durable-crash-breadcrumb', () => ({
  recordDurableCrashBreadcrumb: mocks.recordBreadcrumb
}))

import { loadMainWindow } from './createMainWindow'
import {
  buildDevServerUnavailableDataUrl,
  loadRendererWindow,
  resolveRendererWindowLoadTarget
} from './load-renderer-window'

type FakeMainWindow = {
  destroyed: boolean
  isDestroyed: () => boolean
  loadURL: Mock<(url: string) => Promise<void>>
  loadFile: Mock<(filePath: string) => Promise<void>>
  webContents: { id: number; session: object; on: Mock }
}

function createFakeMainWindow(): FakeMainWindow {
  return {
    destroyed: false,
    isDestroyed() {
      return this.destroyed
    },
    loadURL: vi.fn(async () => {}),
    loadFile: vi.fn(async () => {}),
    webContents: { id: 1, session: {}, on: vi.fn() }
  }
}

function asBrowserWindow(win: FakeMainWindow): BrowserWindow {
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: loadMainWindow reads only isDestroyed, loadURL, loadFile, and webContents
  return win as unknown as BrowserWindow
}

function makeLoadError(code: string, url: string): Error & { code: string } {
  return Object.assign(new Error(`${code} loading '${url}'`), { code })
}

describe('loadMainWindow and loadRendererWindow dev fallback', () => {
  let scratch = ''

  beforeEach(() => {
    scratch = mkdtempSync(join(tmpdir(), 'karas-load-renderer-window-'))
    mocks.staticHtmlDir = scratch
    mocks.isPackaged = false
    mocks.shouldUseDarkColors = true
    mocks.installHangStackPolicy.mockReset()
    mocks.recordBreadcrumb.mockReset()
    vi.stubEnv('ELECTRON_RENDERER_URL', '')
  })

  afterEach(() => {
    vi.unstubAllEnvs()
    rmSync(scratch, { recursive: true, force: true })
  })

  it('loads the dev URL directly when the dev server is reachable', async () => {
    vi.stubEnv('ELECTRON_RENDERER_URL', 'http://localhost:15266')
    const win = createFakeMainWindow()
    const onLoaded = vi.fn()
    const onError = vi.fn()

    loadMainWindow(asBrowserWindow(win), { onLoaded, onError })
    await vi.waitFor(() => expect(onLoaded).toHaveBeenCalledTimes(1))

    expect(win.loadURL).toHaveBeenCalledExactlyOnceWith('http://localhost:15266')
    expect(win.loadFile).not.toHaveBeenCalled()
    expect(mocks.installHangStackPolicy).toHaveBeenCalledWith(
      win.webContents,
      'http://localhost:15266'
    )
    expect(onLoaded).toHaveBeenCalledTimes(1)
    expect(onError).not.toHaveBeenCalled()
    expect(mocks.recordBreadcrumb).not.toHaveBeenCalled()
    expect(process.env.ELECTRON_RENDERER_URL).toBe('http://localhost:15266')
  })

  it('resolves secondary window HTML paths against ELECTRON_RENDERER_URL with or without trailing slash', () => {
    vi.stubEnv('ELECTRON_RENDERER_URL', 'http://localhost:15266/')
    expect(resolveRendererWindowLoadTarget('space.html')).toEqual({
      kind: 'dev-url',
      url: 'http://localhost:15266/space.html',
      fallbackHtmlPath: join(scratch, 'renderer', 'space.html')
    })

    vi.stubEnv('ELECTRON_RENDERER_URL', 'http://localhost:15266')
    expect(resolveRendererWindowLoadTarget('popout.html')).toEqual({
      kind: 'dev-url',
      url: 'http://localhost:15266/popout.html',
      fallbackHtmlPath: join(scratch, 'renderer', 'popout.html')
    })
  })

  it.each(['ERR_CONNECTION_REFUSED', 'ERR_CONNECTION_RESET'])(
    'falls back to static index.html and clears dead ELECTRON_RENDERER_URL on %s',
    async (errorCode) => {
      const devUrl = 'http://localhost:15266'
      vi.stubEnv('ELECTRON_RENDERER_URL', devUrl)
      const staticHtmlPath = join(scratch, 'renderer', 'index.html')
      mkdirSync(dirname(staticHtmlPath), { recursive: true })
      writeFileSync(staticHtmlPath, '<!doctype html><title>Karas</title>')
      expect(existsSync(staticHtmlPath)).toBe(true)

      const win = createFakeMainWindow()
      win.loadURL.mockRejectedValueOnce(makeLoadError(errorCode, devUrl))
      const onLoaded = vi.fn()
      const onError = vi.fn()

      loadMainWindow(asBrowserWindow(win), { onLoaded, onError })
      await vi.waitFor(() => expect(onLoaded).toHaveBeenCalledTimes(1))

      expect(win.loadURL).toHaveBeenCalledExactlyOnceWith(devUrl)
      expect(win.loadFile).toHaveBeenCalledExactlyOnceWith(staticHtmlPath)
      expect(process.env.ELECTRON_RENDERER_URL).toBeUndefined()
      expect(mocks.installHangStackPolicy).toHaveBeenLastCalledWith(
        win.webContents,
        pathToFileURL(staticHtmlPath).href
      )
      expect(onLoaded).toHaveBeenCalledTimes(1)
      expect(onError).not.toHaveBeenCalled()
      expect(mocks.recordBreadcrumb).not.toHaveBeenCalled()
    }
  )

  it('reports the fallback error if static index.html exists but loadFile also fails', async () => {
    const devUrl = 'http://localhost:15266'
    vi.stubEnv('ELECTRON_RENDERER_URL', devUrl)
    const staticHtmlPath = join(scratch, 'renderer', 'index.html')
    mkdirSync(dirname(staticHtmlPath), { recursive: true })
    writeFileSync(staticHtmlPath, '<!doctype html>')

    const win = createFakeMainWindow()
    win.loadURL.mockRejectedValueOnce(makeLoadError('ERR_CONNECTION_REFUSED', devUrl))
    win.loadFile.mockRejectedValueOnce(makeLoadError('ERR_FILE_NOT_FOUND', staticHtmlPath))
    const onLoaded = vi.fn()
    const onError = vi.fn()

    loadMainWindow(asBrowserWindow(win), { onLoaded, onError })
    await vi.waitFor(() => expect(onError).toHaveBeenCalledTimes(1))

    expect(onLoaded).not.toHaveBeenCalled()
    expect(mocks.recordBreadcrumb).toHaveBeenCalledWith('main_window_load_failed', {
      errorCode: 'ERR_FILE_NOT_FOUND'
    })
  })

  it('renders an opaque readable recovery page when dev server refuses connection and static index.html is missing', async () => {
    const devUrl = 'http://localhost:15266'
    vi.stubEnv('ELECTRON_RENDERER_URL', devUrl)

    const win = createFakeMainWindow()
    win.loadURL.mockRejectedValueOnce(makeLoadError('ERR_CONNECTION_REFUSED', devUrl))
    const onLoaded = vi.fn()
    const onError = vi.fn()

    loadMainWindow(asBrowserWindow(win), { onLoaded, onError })
    await vi.waitFor(() => expect(onError).toHaveBeenCalledTimes(1))

    expect(win.loadFile).not.toHaveBeenCalled()
    expect(win.loadURL).toHaveBeenCalledTimes(2)
    const fallbackUrl = win.loadURL.mock.calls[1]?.[0] ?? ''
    expect(fallbackUrl.startsWith('data:text/html;charset=utf-8,')).toBe(true)
    const decoded = decodeURIComponent(fallbackUrl.slice('data:text/html;charset=utf-8,'.length))
    expect(decoded).toContain('http://localhost:15266')
    expect(decoded).toContain('ERR_CONNECTION_REFUSED')
    expect(decoded).toContain('pnpm run dev')
    expect(decoded).toContain('background: #111214;')
    expect(onLoaded).not.toHaveBeenCalled()
    expect(onError).toHaveBeenCalledTimes(1)
    expect(mocks.recordBreadcrumb).toHaveBeenCalledWith('main_window_load_failed', {
      errorCode: 'ERR_CONNECTION_REFUSED'
    })
  })

  it('escapes HTML characters and supports light mode in the recovery page', () => {
    const dataUrl = buildDevServerUnavailableDataUrl({
      devUrl: 'http://localhost:15266/?x=<script>"&\'',
      errorCode: 'ERR_CONNECTION_REFUSED',
      htmlPath: '/tmp/<dir>/index.html',
      darkMode: false
    })
    const decoded = decodeURIComponent(dataUrl.slice('data:text/html;charset=utf-8,'.length))
    expect(decoded).toContain('background: #f6f7f9;')
    expect(decoded).not.toContain('<script>')
    expect(decoded).toContain('&lt;script&gt;&quot;&amp;&#39;')
    expect(decoded).toContain('/tmp/&lt;dir&gt;/index.html')
  })

  it('still reports original error when rendering the recovery page rejects', async () => {
    const devUrl = 'http://localhost:15266'
    vi.stubEnv('ELECTRON_RENDERER_URL', devUrl)
    const win = createFakeMainWindow()
    const originalError = makeLoadError('ERR_CONNECTION_REFUSED', devUrl)
    win.loadURL.mockRejectedValueOnce(originalError).mockRejectedValueOnce(new Error('ERR_FAILED'))
    const onError = vi.fn()

    await loadRendererWindow(win, { html: 'index.html', observer: { onError } })

    expect(onError).toHaveBeenCalledExactlyOnceWith(originalError)
  })

  it('does not fall back on non-unreachable errors like ERR_CERT_INVALID', async () => {
    const devUrl = 'http://localhost:15266'
    vi.stubEnv('ELECTRON_RENDERER_URL', devUrl)
    const staticHtmlPath = join(scratch, 'renderer', 'index.html')
    mkdirSync(dirname(staticHtmlPath), { recursive: true })
    writeFileSync(staticHtmlPath, '<!doctype html>')

    const win = createFakeMainWindow()
    win.loadURL.mockRejectedValueOnce(makeLoadError('ERR_CERT_INVALID', devUrl))
    const onError = vi.fn()

    loadMainWindow(asBrowserWindow(win), { onError })
    await vi.waitFor(() => expect(onError).toHaveBeenCalledTimes(1))

    expect(win.loadURL).toHaveBeenCalledTimes(1)
    expect(win.loadFile).not.toHaveBeenCalled()
    expect(process.env.ELECTRON_RENDERER_URL).toBe(devUrl)
    expect(mocks.recordBreadcrumb).toHaveBeenCalledWith('main_window_load_failed', {
      errorCode: 'ERR_CERT_INVALID'
    })
  })

  it('does not fall back or record a breadcrumb on ERR_ABORTED', async () => {
    const devUrl = 'http://localhost:15266'
    vi.stubEnv('ELECTRON_RENDERER_URL', devUrl)
    const staticHtmlPath = join(scratch, 'renderer', 'index.html')
    mkdirSync(dirname(staticHtmlPath), { recursive: true })
    writeFileSync(staticHtmlPath, '<!doctype html>')

    const win = createFakeMainWindow()
    win.loadURL.mockRejectedValueOnce(makeLoadError('ERR_ABORTED', devUrl))
    const onError = vi.fn()

    loadMainWindow(asBrowserWindow(win), { onError })
    await vi.waitFor(() => expect(onError).toHaveBeenCalledTimes(1))

    expect(win.loadURL).toHaveBeenCalledTimes(1)
    expect(win.loadFile).not.toHaveBeenCalled()
    expect(process.env.ELECTRON_RENDERER_URL).toBe(devUrl)
    expect(mocks.recordBreadcrumb).not.toHaveBeenCalled()
  })

  it('does not fall back when the window is already destroyed', async () => {
    const devUrl = 'http://localhost:15266'
    vi.stubEnv('ELECTRON_RENDERER_URL', devUrl)
    const win = createFakeMainWindow()
    win.loadURL.mockImplementationOnce(async () => {
      win.destroyed = true
      throw makeLoadError('ERR_CONNECTION_REFUSED', devUrl)
    })
    const onError = vi.fn()

    loadMainWindow(asBrowserWindow(win), { onError })
    await vi.waitFor(() => expect(onError).toHaveBeenCalledTimes(1))

    expect(win.loadURL).toHaveBeenCalledTimes(1)
    expect(win.loadFile).not.toHaveBeenCalled()
    expect(mocks.recordBreadcrumb).not.toHaveBeenCalled()
  })

  it('ignores ELECTRON_RENDERER_URL in packaged builds and loads static HTML directly', async () => {
    mocks.isPackaged = true
    vi.stubEnv('ELECTRON_RENDERER_URL', 'http://localhost:15266')
    const win = createFakeMainWindow()
    const onLoaded = vi.fn()

    loadMainWindow(asBrowserWindow(win), { onLoaded })
    await vi.waitFor(() => expect(onLoaded).toHaveBeenCalledTimes(1))

    expect(win.loadURL).not.toHaveBeenCalled()
    expect(win.loadFile).toHaveBeenCalledExactlyOnceWith(join(scratch, 'renderer', 'index.html'))
  })

  it.each(['not-a-url', 'file:///tmp/evil.html', '   '])(
    'ignores invalid or non-http ELECTRON_RENDERER_URL (%s) and loads static HTML',
    async (badUrl) => {
      vi.stubEnv('ELECTRON_RENDERER_URL', badUrl)
      const win = createFakeMainWindow()

      await loadRendererWindow(win, { html: 'index.html' })

      expect(win.loadURL).not.toHaveBeenCalled()
      expect(win.loadFile).toHaveBeenCalledExactlyOnceWith(join(scratch, 'renderer', 'index.html'))
    }
  )

  it('reports static file load failures when ELECTRON_RENDERER_URL is unset', async () => {
    const win = createFakeMainWindow()
    win.loadFile.mockRejectedValueOnce(makeLoadError('ERR_FILE_NOT_FOUND', 'file:///index.html'))
    const onError = vi.fn()

    loadMainWindow(asBrowserWindow(win), { onError })
    await vi.waitFor(() => expect(onError).toHaveBeenCalledTimes(1))
    expect(mocks.recordBreadcrumb).toHaveBeenCalledWith('main_window_load_failed', {
      errorCode: 'ERR_FILE_NOT_FOUND'
    })
  })
})
