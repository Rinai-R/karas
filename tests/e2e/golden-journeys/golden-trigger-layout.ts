import { join } from 'node:path'
import {
  expect,
  type ElectronApplication,
  type Locator,
  type Page
} from '@stablyai/playwright-test'

const viewport = { width: 1440, height: 900 }

export async function sizeTriggerWindow(app: ElectronApplication, page: Page) {
  const win = await app.browserWindow(page)
  try {
    await win.evaluate(
      (window, { width, height }) => window.setContentSize(width, height),
      viewport
    )
    await expect
      .poll(() => page.evaluate(() => ({ width: innerWidth, height: innerHeight })))
      .toEqual(viewport)
  } finally {
    await win.dispose()
  }
}

export async function captureTriggers(page: Page, name: string, theme: 'dark' | 'light') {
  const dir = process.env.KARAS_TRIGGER_SHOTS
  if (!dir) {
    return
  }
  const root = page.locator('html')
  await expect(root).toHaveClass(new RegExp(`\\b${theme}\\b`))
  await expect(root).toHaveAttribute(
    'data-window-material',
    process.platform === 'linux' ? 'translucent' : 'blur'
  )
  await expect(root).toHaveAttribute('data-window-chrome-translucent', 'true')
  await page.mouse.move(0, 0)
  await expect(page.locator('[data-workspace-board-moved-hint]')).toBeHidden({ timeout: 20_000 })
  await expect(page.locator('[data-setup-script-prompt-layer]')).toBeHidden()
  const png = await page.screenshot({
    path: join(dir, `${name}.png`),
    animations: 'disabled',
    omitBackground: true,
    scale: 'device'
  })
  // PNG IHDR reports the captured pixels even when Chromium emulates a different display.
  expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([
    viewport.width * 2,
    viewport.height * 2
  ])
}

export async function pressWithoutMovement(page: Page, button: Locator) {
  await button.hover()
  const targets = button.or(button.getByTestId('trigger-history-dot'))
  const bounds = () =>
    targets.evaluateAll((elements) =>
      elements.map((element) => {
        const { x, y, width, height } = element.getBoundingClientRect()
        return { x, y, width, height }
      })
    )
  const before = await bounds()
  await page.mouse.down()
  try {
    // Include intermediate frames so a press that springs back to rest still fails.
    const movement = await targets.evaluateAll(async (elements, start) => {
      let max = 0
      const until = performance.now() + 200
      do {
        for (const [index, element] of elements.entries()) {
          const rect = element.getBoundingClientRect()
          for (const key of ['x', 'y', 'width', 'height'] as const) {
            max = Math.max(max, Math.abs(rect[key] - start[index][key]))
          }
        }
        const frame = Promise.withResolvers<number>()
        requestAnimationFrame(frame.resolve)
        await frame.promise
      } while (performance.now() < until)
      return max
    }, before)
    expect(movement).toBe(0)
    expect(await bounds()).toEqual(before)
  } finally {
    await page.mouse.up()
  }
}

export async function toggleInPlace(page: Page, toggle: Locator, checked: boolean) {
  await expect(toggle).toBeEnabled()
  await expect(toggle).toHaveAttribute('aria-checked', String(!checked))
  const original = await toggle.elementHandle()
  try {
    await pressWithoutMovement(page, toggle)
    await expect(toggle).toHaveAttribute('aria-checked', String(checked))
    await expect(toggle).toHaveAttribute('aria-busy', 'false')
    await expect(toggle).toHaveAttribute('aria-checked', String(checked))
    expect(await toggle.evaluate((node, previous) => node === previous, original)).toBe(true)
  } finally {
    await original.dispose()
  }
}

export async function expectSeparateRunDots(
  app: ElectronApplication,
  page: Page,
  history: Locator
) {
  const dots = history.getByTestId('trigger-history-dot')
  await expect(dots.first()).toBeInViewport({ ratio: 1 })
  await expect(dots.nth(1)).toBeInViewport({ ratio: 1 })
  const [top, bottom] = await dots.evaluateAll((nodes) =>
    nodes.slice(0, 2).map((node) => {
      const { x, width, y, height } = node.getBoundingClientRect()
      return { center: x + width / 2, y, height }
    })
  )
  expect(top.center).toBe(bottom.center)
  const y = Math.ceil(top.y + top.height) + 2
  const height = Math.floor(bottom.y) - y - 2
  expect(height).toBeGreaterThan(4)
  // Inspect the actual gap, including pseudo-elements and background images. Horizontal rules span the strip.
  const gap = await page.screenshot({
    scale: 'css',
    clip: { x: Math.floor(top.center) - 4, y, width: 9, height }
  })
  const stripeRows = await app.evaluate(({ nativeImage }, png) => {
    const image = nativeImage.createFromBuffer(Buffer.from(png, 'base64'))
    const { width, height } = image.getSize()
    const pixels = image.toBitmap()
    let count = 0
    for (let row = 0; row < height; row++) {
      const start = row * width * 4
      const center = pixels.subarray(start + 2 * 4, start + (width - 2) * 4)
      if (center.some((value, i) => Math.abs(value - pixels[start + (i % 4)]) > 2)) {
        count++
      }
    }
    return count
  }, gap.toString('base64'))
  expect(stripeRows, 'No vertical line connecting adjacent runs').toBeLessThan(height / 4)
}
