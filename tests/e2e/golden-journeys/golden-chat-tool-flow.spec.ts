import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { expect, test, type Locator, type Page, type TestInfo } from '@stablyai/playwright-test'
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
import { dismissSetupScriptPrompts } from '../workspaces/sidebar/sidebar-setup-prompt'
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
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'karas-pi-tool-flow-e2e-'))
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

type FrameRow = { title: string; running: boolean; height: number }

/** Records every drawn frame of the tool rows from now on, so motion is checked as painted. */
async function recordToolRowFrames(page: Page): Promise<void> {
  await page.evaluate((selector) => {
    const frames: FrameRow[][] = []
    const w = window as unknown as { __toolRowFrames: FrameRow[][] }
    w.__toolRowFrames = frames
    const tick = (): void => {
      frames.push(
        [...document.querySelectorAll(selector)].map((row) => ({
          title: (row.querySelector('button')?.textContent ?? '').replace(/\s+/g, ' ').trim(),
          running: row.querySelector('[data-nc-running-arc]') !== null,
          height: Math.round(row.getBoundingClientRect().height)
        }))
      )
      requestAnimationFrame(tick)
    }
    requestAnimationFrame(tick)
  }, ROW)
}

async function readToolRowFrames(page: Page): Promise<FrameRow[][]> {
  return page.evaluate(
    () => (window as unknown as { __toolRowFrames: FrameRow[][] }).__toolRowFrames
  )
}

/** Heights one row drew, in order, collapsed to the frames where it changed. */
function heightSteps(frames: FrameRow[][], titlePart: string): number[] {
  const steps: number[] = []
  for (const frame of frames) {
    const row = frame.find((r) => r.title.includes(titlePart))
    if (row && steps.at(-1) !== row.height) {
      steps.push(row.height)
    }
  }
  return steps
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

const T = { timeout: 30_000 }
const F = { force: true }

async function withPiChat(
  testInfo: TestInfo,
  run: (page: Page, chat: Locator) => Promise<void>,
  capture = false
) {
  test.setTimeout(150_000)
  const repoPath = createSeededTestRepo({ publishPath: false })
  const stub = createPiStubBin()
  const pathKey = Object.keys(process.env).find((key) => key.toLowerCase() === 'path') ?? 'PATH'
  const session = createRestartSession(testInfo, {
    [pathKey]: [stub.binDir, process.env[pathKey] ?? ''].filter(Boolean).join(path.delimiter)
  })
  let app: Awaited<ReturnType<typeof session.launch>>['app'] | undefined
  try {
    const launched = await session.launch({
      extraArgs: capture ? ['--force-device-scale-factor=2'] : []
    })
    app = launched.app
    const page = launched.page
    if (capture) {
      const win = await app.browserWindow(page)
      try {
        await win.evaluate((window) => window.setContentSize(1360, 900))
      } finally {
        await win.dispose()
      }
    }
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

    await page.getByRole('button', { name: 'New tab', exact: true }).last().click(F)
    const piItem = page.getByRole('menuitem', { name: /^Pi(?:\s|$)/i }).first()
    await expect(piItem).toBeVisible(T)
    await piItem.click(F)
    const chat = page.locator('[data-native-chat-root="true"]').last()
    await expect(chat).toBeVisible(T)
    await run(page, chat)
  } finally {
    await session.dispose(app)
    cleanupTestRepository(repoPath)
    fs.rmSync(stub.dir, { recursive: true, force: true })
  }
}

test('chat tool flow: fresh defaults, aligned rows, one font, recent calls fold after the reply @golden', async (// oxlint-disable-next-line no-empty-pattern -- Owns its app launch through a restart session.
{}, testInfo) => {
  await withPiChat(testInfo, async (page, chat) => {
    await chat.getByRole('textbox').click(F)
    await page.keyboard.type('run tool flow check')
    await recordToolRowFrames(page)
    await chat.getByRole('button', { name: 'Send', exact: true }).click(F)
    await expect(chat.getByRole('button', { name: 'Yes', exact: true })).toBeVisible(T)
    await expect(chat.locator(ROW)).toHaveCount(5, T)
    // The held call outlives the running-state delay, so it shows as running.
    await expect(chat.locator(ROW).last().locator('[data-nc-running-arc]')).toBeVisible(T)

    // Fast calls (60ms) never flash a running state; only the held call ever drew one.
    const liveFrames = await readToolRowFrames(page)
    const everRunning = new Set(
      liveFrames.flatMap((frame) => frame.filter((r) => r.running).map((r) => r.title))
    )
    expect([...everRunning].every((title) => title.includes('rm scratch.md'))).toBe(true)
    // A body that arrives while the row is on screen grows over several frames instead of popping in.
    const wcSteps = heightSteps(liveFrames, 'wc -l scratch.md')
    expect(wcSteps.length).toBeGreaterThanOrEqual(4)
    expect(Math.max(...wcSteps)).toBeGreaterThan(wcSteps[0]! + 20)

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
    // Collapsed rows stack tight: each row's top sits at most 28px below the one above (24px row + 2px gap).
    await expect
      .poll(async () => {
        const tops = await chat
          .locator(ROW)
          .evaluateAll((rows) => rows.map((row) => row.getBoundingClientRect().top))
        return Math.max(...tops.slice(1).map((top, i) => top - tops[i]!))
      }, T)
      .toBeLessThanOrEqual(28)
    // Tool rows and diff rows place their text at the same height, so the stack reads evenly spaced.
    const textOffsets = await chat.locator(ROW).evaluateAll((rows) =>
      rows.map((row) => {
        const walker = document.createTreeWalker(row.querySelector('button')!, NodeFilter.SHOW_TEXT)
        let node = walker.nextNode()
        while (node && (!node.textContent?.trim() || node.parentElement?.closest('.sr-only'))) {
          node = walker.nextNode()
        }
        const range = document.createRange()
        range.selectNodeContents(node!)
        const text = range.getBoundingClientRect()
        return Math.round((text.top - row.getBoundingClientRect().top) * 2) / 2
      })
    )
    expect(Math.max(...textOffsets) - Math.min(...textOffsets)).toBeLessThanOrEqual(0.5)
    await page.screenshot({ path: '.cache/e2e-chat-tool-flow-settled.png' })

    // A malformed tool call from the agent stays inside its own row; the workspace keeps drawing.
    await chat.getByRole('textbox').click(F)
    await page.keyboard.type('send malformed call')
    await chat.getByRole('button', { name: 'Send', exact: true }).click(F)
    await expect(chat).toContainText('Malformed call sent.', T)
    await expect(chat.getByText('Tool flow round done.')).toBeVisible()
    await expect(chat.locator(ROW)).toHaveCount(6, T)
    // Opening the malformed call's row draws it; nothing falls back to an error surface.
    await chat.locator(ROW).last().locator('button').first().click(F)
    await expect(page.getByRole('alert').filter({ hasText: 'couldn’t be shown' })).toHaveCount(0)
    await expect(chat.getByRole('textbox')).toBeVisible()
  })
})

async function expectHighlighted(code: Locator) {
  await expect(code).toBeVisible(T)
  await expect
    .poll(
      () =>
        code.locator('span[style*="color"]').evaluateAll((tokens) => {
          const colors = tokens.map((token) => getComputedStyle(token).color)
          return new Set(colors).size
        }),
      T
    )
    .toBeGreaterThan(1)
}

test('chat tool flow: Python and JavaScript execution summaries, highlighted code and distinct output @golden', async (// oxlint-disable-next-line no-empty-pattern -- Owns its app launch through a restart session.
{}, testInfo) => {
  const dir = process.env.KARAS_EVAL_SHOTS
  await withPiChat(
    testInfo,
    async (page, chat) => {
      const sidebar = page.locator('[data-contextual-tour-target="sidebar-navigation"]')
      await expect(sidebar).toBeVisible(T)
      await expect(sidebar.getByRole('button', { name: 'New chat', exact: true })).toHaveCount(0)
      await chat.getByRole('textbox').click(F)
      await page.keyboard.type('Compare the samples in Python and JavaScript.')
      await chat.getByRole('button', { name: 'Send', exact: true }).click(F)
      await expect(chat).toContainText('Two of the three responses took less than 30 ms.', T)
      const rows = chat.locator(ROW)
      await expect(rows).toHaveCount(2, T)
      const samples = [
        {
          language: 'Python',
          title: 'Summarize response times',
          code: 'from statistics import median\n\ntimes = [18, 24, 31]\nprint(f"Median: {median(times)} ms")',
          output: '[backgrounded as samples-1]'
        },
        {
          language: 'JavaScript',
          title: 'Count fast responses',
          code: 'const times = [18, 24, 31]\nconst fast = times.filter(ms => ms < 30)\nconsole.log(`${fast.length} fast responses`)',
          output: '2 fast responses'
        }
      ]
      for (const [index, sample] of samples.entries()) {
        const row = rows.nth(index)
        const header = row.locator('button[aria-expanded]')
        await expect(header).toHaveAttribute('aria-expanded', 'false', T)
        await expect(header).toContainText(sample.language, { useInnerText: true })
        await expect(header).toContainText(sample.title, { useInnerText: true })
        await expect(header).not.toContainText(/[{}]|"(?:language|code|title)"|\[py\]|\[js\]/)
        await header.click(F)
        const code = row.getByTestId('native-chat-execution-code')
        const output = row.getByTestId('native-chat-execution-output')
        await expect(code).toHaveText(sample.code, T)
        await expectHighlighted(code)
        await expect(output).toBeVisible(T)
        await expect(output).toHaveText(sample.output)
        await expect(row).not.toContainText(/"(?:language|code|title)"\s*:|\[py\]/)
      }
      if (!dir) {
        return
      }
      await page.mouse.move(0, 0)
      await expect(page.locator('[data-workspace-board-moved-hint]')).toBeHidden(T)
      await dismissSetupScriptPrompts(page)
      for (const theme of ['dark', 'light'] as const) {
        await page.evaluate((theme) => window.__store!.getState().updateSettings({ theme }), theme)
        await expect(page.locator('html')).toHaveClass(new RegExp(`\\b${theme}\\b`))
        for (const row of await rows.all()) {
          await expectHighlighted(row.getByTestId('native-chat-execution-code'))
          await expect(row).toBeInViewport({ ratio: 1 })
        }
        const updates = page.getByRole('complementary', { name: 'Agent CLI updates' })
        if (await updates.isVisible()) {
          await updates.getByRole('button', { name: 'Close' }).click(F)
          await expect(updates).toBeHidden(T)
          await page.mouse.move(0, 0)
        }
        const png = await page.screenshot({
          path: path.join(dir, `${theme}.png`),
          animations: 'disabled',
          omitBackground: true,
          scale: 'device'
        })
        expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([2720, 1800])
      }
    },
    Boolean(dir)
  )
})
