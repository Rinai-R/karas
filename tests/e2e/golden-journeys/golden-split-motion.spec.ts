import path from 'node:path'
import { expect, type Page } from '@stablyai/playwright-test'
import { test } from '../desktop/electron-fixtures/orca-app'
import { ensureTerminalVisible } from '../desktop/renderer-probes/store'
import { focusActiveTerminalInput, waitForActivePanePtyId } from '../terminal/input/terminal'
import {
  waitForActiveTerminalManager,
  waitForPaneCount
} from '../terminal/layout/terminal-pane-operations'
import { resolveActiveTabId } from '../terminal/layout/terminal-pane-identity'
import { SORTABLE_TAB } from '../terminal/layout/terminal-tab-menu'

const mac = process.platform === 'darwin'
const right = mac ? 'Meta+d' : 'Control+Shift+d'
const down = mac ? 'Meta+Shift+d' : 'Alt+Shift+d'

// Pause the renderer's actual effects before they can finish between Playwright round trips.
async function observeSplit(page: Page) {
  return page.evaluateHandle(
    (tabId) => {
      const manager = tabId ? window.__paneManagers?.get(tabId) : null
      const source = manager?.getActivePane()
      const insertedSizes = new Set<string>()
      const sizes: string[] = []
      const subscription = source?.terminal.onResize(({ cols, rows }) =>
        sizes.push(`${cols}x${rows}`)
      )
      const effects: Animation[] = []
      let frame = 0
      const sample = (): void => {
        const active = manager?.getActivePane()
        if (active && active.id !== source?.id) {
          insertedSizes.add(`${active.terminal.cols}x${active.terminal.rows}`)
        }
        for (const animation of document.getAnimations()) {
          if (animation.id.startsWith('split-') && !effects.includes(animation)) {
            animation.pause()
            effects.push(animation)
          }
        }
        frame = requestAnimationFrame(sample)
      }
      sample()
      return {
        effects,
        sizes,
        insertedSizes,
        stop() {
          cancelAnimationFrame(frame)
          subscription?.dispose()
        }
      }
    },
    await resolveActiveTabId(page)
  )
}

async function captureSplit(page: Page, name: string, action: () => Promise<void>): Promise<void> {
  const probe = await observeSplit(page)
  await action()
  const terminal = name.startsWith('terminal')
  await expect
    .poll(() => probe.evaluate(({ effects }) => effects.map((item) => item.id)))
    .toEqual(
      expect.arrayContaining(['split-line', 'split-highlight', `split-${name.split('-')[1]}`])
    )
  const dir = process.env.KARAS_SPLIT_EVIDENCE_DIR
  const dimensions = new Set<string>()
  for (const [label, time] of [
    ['start', 0],
    ['middle', 45],
    ['end', 180]
  ] as const) {
    const boxes = await probe.evaluate(({ effects }, ms) => {
      for (const effect of effects) {
        effect.currentTime = ms
      }
      return effects.flatMap(({ effect }) => {
        const node = effect instanceof KeyframeEffect ? effect.target : null
        if (!node?.matches('.xterm-container, [data-split-child], [data-split-overlay]')) {
          return []
        }
        return [[node.clientWidth, node.clientHeight]]
      })
    }, time)
    expect(boxes).toHaveLength(terminal ? 1 : 2)
    dimensions.add(JSON.stringify(boxes))
    if (dir) {
      await page.screenshot({ path: path.join(dir, `${name}-${label}.png`) })
    }
  }
  expect(dimensions.size).toBe(1)
  if (terminal) {
    await waitForActivePanePtyId(page)
    await expect.poll(() => probe.evaluate(({ insertedSizes }) => insertedSizes.size)).toBe(1)
  }
  const result = await probe.evaluate(({ effects, sizes, insertedSizes, stop }) => {
    stop()
    for (const animation of effects) {
      animation.finish()
    }
    return { sizes, insertedSizes: [...insertedSizes] }
  })
  if (terminal) {
    expect(result.sizes).toHaveLength(1)
    expect(result.insertedSizes).toEqual(result.sizes)
  }
  await probe.dispose()
  await expect
    .poll(() =>
      page.evaluate(() => document.getAnimations().some((item) => item.id.startsWith('split-')))
    )
    .toBe(false)
}

test('terminal and tab splits reveal only the inserted side at final grid size @golden', async ({
  orcaPage: page,
  electronApp
}) => {
  const win = await electronApp.browserWindow(page)
  try {
    await win.evaluate((window) => window.setContentSize(1360, 840))
    await expect.poll(() => page.evaluate(() => [innerWidth, innerHeight])).toEqual([1360, 840])
  } finally {
    await win.dispose()
  }
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await ensureTerminalVisible(page, 30_000)
  await page.evaluate(() =>
    window.__store!.getState().updateSettings({ uiLanguage: 'en', reduceVisualEffects: false })
  )
  await waitForActiveTerminalManager(page)
  await waitForActivePanePtyId(page)
  const errors: string[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') {
      errors.push(message.text())
    }
  })
  await focusActiveTerminalInput(page)
  await page.keyboard.type('echo split-grid')
  await page.keyboard.press('Enter')
  await captureSplit(page, 'terminal-right', () => page.keyboard.press(right))
  await waitForPaneCount(page, 2)
  await waitForActivePanePtyId(page)
  await focusActiveTerminalInput(page)
  await captureSplit(page, 'terminal-down', () => page.keyboard.press(down))
  await waitForPaneCount(page, 3)
  await waitForActivePanePtyId(page)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await focusActiveTerminalInput(page)
  const reduced = await observeSplit(page)
  await page.keyboard.press(right)
  await waitForPaneCount(page, 4)
  expect(
    await reduced.evaluate(({ effects, stop }) => {
      stop()
      return effects.map((item) => item.id)
    })
  ).toEqual([])
  await reduced.dispose()
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  for (const side of ['Left', 'Right']) {
    const tabs = page.locator(`${SORTABLE_TAB}:visible`)
    const count = await tabs.count()
    await page.keyboard.press(mac ? 'Meta+t' : 'Control+t')
    await expect(tabs).toHaveCount(count + 1)
    await waitForActivePanePtyId(page)
    const id = await resolveActiveTabId(page)
    await page.locator(`${SORTABLE_TAB}[data-tab-id="${id}"]`).click({ button: 'right' })
    await page.getByRole('menuitem', { name: /Move Tab to Split/i }).hover()
    const item = page.getByRole('menuitem', { name: new RegExp(`^${side}`) })
    await captureSplit(page, `group-${side.toLowerCase()}`, () => item.click())
  }
  expect(errors).toEqual([])
})
