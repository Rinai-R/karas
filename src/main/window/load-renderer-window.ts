import { access } from 'node:fs/promises'
import { pathToFileURL } from 'node:url'
import { app, nativeTheme, type BrowserWindow } from 'electron'
import { desktopRendererHtmlPath } from './desktop-bundle-paths'
import type { MainWindowLoadObserver } from './main-window/main-window-contracts'
import { mainWindowLoadErrorCode } from './renderer-recovery/main-window-load-error-code'

const DEV_SERVER_UNREACHABLE_ERROR_CODES: Record<string, true> = {
  ERR_CONNECTION_REFUSED: true,
  ERR_CONNECTION_RESET: true,
  ERR_CONNECTION_CLOSED: true,
  ERR_EMPTY_RESPONSE: true,
  ERR_ADDRESS_UNREACHABLE: true,
  ERR_CONNECTION_FAILED: true
}

export type RendererWindowLoadTarget =
  | { kind: 'dev-url'; url: string; fallbackHtmlPath: string }
  | { kind: 'file'; htmlPath: string; documentUrl: string }

export type LoadRendererWindowTargetWindow = Pick<
  BrowserWindow,
  'isDestroyed' | 'loadFile' | 'loadURL'
>

export type LoadRendererWindowOptions = {
  html: string
  observer?: MainWindowLoadObserver
  onDocumentUrl?: (documentUrl: string) => void
  onFailure?: (error: Error, errorCode: string) => void
  logPrefix?: string
  hasStaticHtml?: (htmlPath: string) => boolean | Promise<boolean>
  isDarkMode?: () => boolean
}

export function isDevServerUnreachableErrorCode(errorCode: string): boolean {
  return Object.hasOwn(DEV_SERVER_UNREACHABLE_ERROR_CODES, errorCode)
}

export function resolveRendererWindowLoadTarget(htmlFile: string): RendererWindowLoadTarget {
  const htmlPath = desktopRendererHtmlPath(htmlFile)
  const rawDevUrl = !app.isPackaged ? process.env.ELECTRON_RENDERER_URL?.trim() : undefined
  if (rawDevUrl) {
    const devUrl = resolveDevHtmlUrl(rawDevUrl, htmlFile)
    if (devUrl) {
      return { kind: 'dev-url', url: devUrl, fallbackHtmlPath: htmlPath }
    }
  }
  return { kind: 'file', htmlPath, documentUrl: pathToFileURL(htmlPath).href }
}

function resolveDevHtmlUrl(rawDevUrl: string, htmlFile: string): string | null {
  try {
    const parsed = new URL(rawDevUrl)
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return null
    }
    if (htmlFile === 'index.html') {
      return rawDevUrl
    }
    const base = rawDevUrl.endsWith('/') ? rawDevUrl : `${rawDevUrl}/`
    return new URL(htmlFile, base).toString()
  } catch {
    return null
  }
}

function escapeHtml(value: string): string {
  return value
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}

export function buildDevServerUnavailableDataUrl(args: {
  devUrl: string
  errorCode: string
  htmlPath: string
  darkMode: boolean
}): string {
  const bg = args.darkMode ? '#111214' : '#f6f7f9'
  const cardBg = args.darkMode ? '#1b1d21' : '#ffffff'
  const fg = args.darkMode ? '#f2f4f8' : '#14171f'
  const muted = args.darkMode ? '#a1a8b8' : '#555d6e'
  const border = args.darkMode ? '#2c3038' : '#d8dde6'
  const codeBg = args.darkMode ? '#121418' : '#eef1f6'
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<title>Karas Dev Server Disconnected</title>
<style>
  html, body {
    margin: 0;
    padding: 0;
    height: 100%;
    background: ${bg};
    color: ${fg};
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
    -webkit-app-region: drag;
  }
  body {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    box-sizing: border-box;
  }
  main {
    -webkit-app-region: no-drag;
    max-width: 520px;
    width: 100%;
    background: ${cardBg};
    border: 1px solid ${border};
    border-radius: 12px;
    padding: 24px;
    line-height: 1.5;
  }
  h1 {
    margin: 0 0 12px;
    font-size: 18px;
    font-weight: 600;
  }
  p {
    margin: 0 0 12px;
    font-size: 13px;
    color: ${muted};
  }
  code {
    display: inline-block;
    padding: 2px 6px;
    border-radius: 4px;
    background: ${codeBg};
    color: ${fg};
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    font-size: 12px;
    word-break: break-all;
  }
</style>
</head>
<body>
  <main>
    <h1>Dev renderer server disconnected</h1>
    <p>Karas could not reach <code>${escapeHtml(args.devUrl)}</code> (<code>${escapeHtml(args.errorCode)}</code>). The Vite dev server exited when the app restarted, and no static renderer build was found at <code>${escapeHtml(args.htmlPath)}</code>.</p>
    <p>Restart from your terminal with <code>pnpm run dev</code>, or build static assets with <code>pnpm run build:electron-vite</code>.</p>
  </main>
</body>
</html>`
  return `data:text/html;charset=utf-8,${encodeURIComponent(html)}`
}

async function fileExists(filePath: string): Promise<boolean> {
  try {
    await access(filePath)
    return true
  } catch {
    return false
  }
}

function reportLoadFailure(cause: unknown, options: LoadRendererWindowOptions): void {
  const error = cause instanceof Error ? cause : new Error(String(cause))
  const errorCode = mainWindowLoadErrorCode(error)
  options.onFailure?.(error, errorCode)
  console.error(`${options.logPrefix ?? '[window]'} Renderer window load failed`, error)
  options.observer?.onError?.(error)
}

export async function loadRendererWindow(
  window: LoadRendererWindowTargetWindow,
  options: LoadRendererWindowOptions
): Promise<void> {
  const target = resolveRendererWindowLoadTarget(options.html)
  if (target.kind === 'file') {
    options.onDocumentUrl?.(target.documentUrl)
    try {
      await window.loadFile(target.htmlPath)
      options.observer?.onLoaded?.()
    } catch (cause) {
      reportLoadFailure(cause, options)
    }
    return
  }

  options.onDocumentUrl?.(target.url)
  try {
    await window.loadURL(target.url)
    options.observer?.onLoaded?.()
  } catch (cause) {
    const error = cause instanceof Error ? cause : new Error(String(cause))
    const errorCode = mainWindowLoadErrorCode(error)
    if (!window.isDestroyed() && isDevServerUnreachableErrorCode(errorCode)) {
      const prefix = options.logPrefix ?? '[window]'
      const hasStatic = options.hasStaticHtml ?? fileExists
      if (await hasStatic(target.fallbackHtmlPath)) {
        // Retire the dead dev URL so backendDocumentRole and later windows use file:// consistently.
        Reflect.deleteProperty(process.env, 'ELECTRON_RENDERER_URL')
        console.warn(
          `${prefix} Dev renderer at ${target.url} is unreachable (${errorCode}); falling back to ${target.fallbackHtmlPath}`
        )
        options.onDocumentUrl?.(pathToFileURL(target.fallbackHtmlPath).href)
        try {
          await window.loadFile(target.fallbackHtmlPath)
          options.observer?.onLoaded?.()
          return
        } catch (fallbackCause) {
          reportLoadFailure(fallbackCause, options)
          return
        }
      }

      console.warn(
        `${prefix} Dev renderer at ${target.url} is unreachable (${errorCode}) and no static build exists at ${target.fallbackHtmlPath}`
      )
      const isDarkMode = options.isDarkMode ?? (() => nativeTheme.shouldUseDarkColors)
      const recoveryUrl = buildDevServerUnavailableDataUrl({
        devUrl: target.url,
        errorCode,
        htmlPath: target.fallbackHtmlPath,
        darkMode: isDarkMode()
      })
      try {
        await window.loadURL(recoveryUrl)
      } catch (recoveryCause) {
        if (!window.isDestroyed()) {
          console.error(`${prefix} Failed to render dev recovery page`, recoveryCause)
        }
      }
    }
    reportLoadFailure(error, options)
  }
}
