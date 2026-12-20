import { expect, test } from '@stablyai/playwright-test'
import { createRestartSession } from '../electron-fixtures/orca-restart'
import { waitForSessionReady } from '../renderer-probes/store'

test('desktop colors follow appearance changes without restarting the window', async (// oxlint-disable-next-line no-empty-pattern -- The restart fixture owns the isolated window.
{}, testInfo) => {
  const session = createRestartSession(testInfo)
  const { app, page } = await session.launch({
    extraArgs: [`--user-data-dir=${session.userDataDir}`]
  })
  try {
    await waitForSessionReady(page)
    const frame = page.locator('.app-shell-frame')
    await expect(frame).toBeVisible()
    for (const theme of ['light', 'dark', 'light'] as const) {
      await page.evaluate((theme) => window.__store?.getState().updateSettings({ theme }), theme)
      const dark = theme === 'dark'
      await expect(frame).toHaveCSS('color', dark ? 'rgb(232, 238, 247)' : 'rgb(22, 30, 42)')
      const colors = await frame.evaluate((element) => {
        const style = getComputedStyle(element)
        const context = document.createElement('canvas').getContext('2d')!
        return ['--desktop-canvas', '--desktop-send', '--desktop-send-ink'].map((key) => {
          context.fillStyle = style.getPropertyValue(key).trim()
          return context.fillStyle
        })
      })
      expect(colors).toEqual(
        dark ? ['#151922', '#e7f3ff', '#16283b'] : ['#f9fbfe', '#263d55', '#ffffff']
      )
    }
  } finally {
    await session.dispose(app)
  }
})
