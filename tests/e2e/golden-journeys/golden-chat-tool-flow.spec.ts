import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { expect, test, type Locator } from '@stablyai/playwright-test'
import {
  attachRepoAndOpenTerminal,
  createRestartSession
} from '../desktop/electron-fixtures/orca-restart'
import {
  ensureTerminalVisible,
  waitForActiveWorktree,
  waitForSessionReady
} from '../desktop/renderer-probes/store'
import { createSeededTestRepo } from '../workspaces/repository-fixtures/seeded-test-repo'
import { cleanupTestRepository } from '../global-teardown'

const STUB = path.join(
  process.cwd(),
  'tests',
  'e2e',
  'fixtures',
  'structured-pi-tool-flow-stub.cjs'
)
const ROW = '[data-native-chat-tool-flow-card], [data-native-chat-diff-flow-card]'

function createPiStubBin() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'orca-pi-tool-flow-e2e-'))
  const binDir = path.join(dir, 'bin')
  const sessions = path.join(dir, 'sessions')
  fs.mkdirSync(binDir, { recursive: true })
  fs.mkdirSync(sessions, { recursive: true })
  const isWin = process.platform === 'win32'
  const wrapperPath = path.join(binDir, isWin ? 'pi.cmd' : 'pi')
  const cmd = `"${process.execPath}" "${STUB}" "${sessions}"`
  const body = isWin ? `@echo off\r\n${cmd} %*\r\n` : `#!/bin/sh\nexec ${cmd} "$@"\n`
  fs.writeFileSync(wrapperPath, body)
  if (!isWin) {
    fs.chmodSync(wrapperPath, 0o755)
  }
  return { dir, binDir, wrapperPath }
}

/** Left edge of each row's leading icon, in document order. */
async function rowIconLefts(chat: Locator): Promise<number[]> {
  return chat.locator(ROW).evaluateAll((rows) =>
    rows.map((row) => {
      const icon = row.querySelector('button svg, button [aria-hidden] svg')
      return icon ? Math.round(icon.getBoundingClientRect().left * 2) / 2 : Number.NaN
    })
  )
}

async function rowExpandedStates(chat: Locator): Promise<(string | null)[]> {
  return chat
    .locator(ROW)
    .evaluateAll((rows) =>
      rows.map(
        (row) => row.querySelector('button[aria-expanded]')?.getAttribute('aria-expanded') ?? null
      )
    )
}

test('chat tool flow: fresh defaults, aligned rows, one font, recent calls fold after the reply @golden', async (// oxlint-disable-next-line no-empty-pattern -- Owns its app launch through a restart session.
{}, testInfo) => {
  test.setTimeout(150_000)
  const repoPath = createSeededTestRepo({ publishPath: false })
  const stub = createPiStubBin()
  const pathKey = Object.keys(process.env).find((key) => key.toLowerCase() === 'path') ?? 'PATH'
  const session = createRestartSession(testInfo, {
    [pathKey]: [stub.binDir, process.env[pathKey] ?? ''].filter(Boolean).join(path.delimiter)
  })
  let app: Awaited<ReturnType<typeof session.launch>>['app'] | undefined
  try {
    const launched = await session.launch()
    app = launched.app
    const page = launched.page
    await waitForSessionReady(page)

    // Fresh profile defaults: chat surface, recent-2 tool flow, native fonts with nothing bundled or installed.
    const defaults = await page.evaluate(() => {
      const settings = window.__store?.getState().settings
      const root = getComputedStyle(document.documentElement)
      return {
        surface: settings?.agentDefaultSurface,
        appFont: root.getPropertyValue('--app-font-family'),
        monoFont: root.getPropertyValue('--font-mono'),
        bodyFont: getComputedStyle(document.body).fontFamily
      }
    })
    expect(defaults.surface).toBe('chat')
    for (const font of [defaults.appFont, defaults.monoFont, defaults.bodyFont]) {
      expect(font).not.toMatch(/Maple|Geist/i)
    }
    expect(defaults.appFont).toMatch(/-apple-system|system-ui/)

    await attachRepoAndOpenTerminal(page, repoPath)
    await waitForActiveWorktree(page)
    await ensureTerminalVisible(page)
    await page.evaluate(async (wrapperPath) => {
      await window.__store?.getState().updateSettings({
        // Labels below are English; a non-English system language would otherwise translate them.
        uiLanguage: 'en',
        nativeChatProviders: { claude: true, codex: true, pi: true },
        defaultTuiAgent: 'pi',
        agentCmdOverrides: { pi: `"${wrapperPath}"` }
      })
    }, stub.wrapperPath)

    const T = { timeout: 30_000 }
    const F = { force: true }
    await page.getByRole('button', { name: 'New tab', exact: true }).last().click(F)
    const piItem = page.getByRole('menuitem', { name: /^Pi(?:\s|$)/i }).first()
    await expect(piItem).toBeVisible(T)
    await piItem.click(F)
    const chat = page.locator('[data-native-chat-root="true"]').last()
    await expect(chat).toBeVisible(T)
    await chat.getByRole('textbox').click(F)
    await page.keyboard.type('run tool flow check')
    await chat.getByRole('button', { name: 'Send', exact: true }).click(F)
    await expect(chat.getByRole('button', { name: 'Yes', exact: true })).toBeVisible(T)
    await expect(chat.locator(ROW)).toHaveCount(5, T)

    // Tool rows (read/bash) and diff rows (write/edit) share one icon column.
    const lefts = await rowIconLefts(chat)
    expect(lefts.every((left) => Number.isFinite(left))).toBe(true)
    expect(new Set(lefts).size).toBe(1)

    // The command title is styled like every other row title: upright, same font as the file rows.
    const titleStyles = await chat.locator(ROW).evaluateAll((rows) =>
      rows.map((row) => {
        const title = row.querySelector('button .text-chat-foreground-strong')
        const style = title ? getComputedStyle(title) : null
        return { family: style?.fontFamily ?? '', italic: style?.fontStyle === 'italic' }
      })
    )
    expect(titleStyles.some((s) => s.italic)).toBe(false)
    expect(new Set(titleStyles.map((s) => s.family)).size).toBe(1)

    // Live turn: recent mode opens only the last two calls (the held fifth has no body yet).
    await page.screenshot({ path: '.cache/e2e-chat-tool-flow-live.png' })
    const live = await rowExpandedStates(chat)
    expect(live.slice(0, 3)).toEqual(['false', 'false', 'false'])
    expect(live[3]).toBe('true')

    // Settled turn: recent mode folds everything, one step looser than running-only.
    await chat.getByRole('button', { name: 'Yes', exact: true }).click(F)
    await expect(chat).toContainText('Tool flow round done.', T)
    await expect
      .poll(async () => (await rowExpandedStates(chat)).filter((s) => s === 'true').length, T)
      .toBe(0)
    await page.screenshot({ path: '.cache/e2e-chat-tool-flow-settled.png' })
  } finally {
    await session.dispose(app)
    cleanupTestRepository(repoPath)
    fs.rmSync(stub.dir, { recursive: true, force: true })
  }
})
