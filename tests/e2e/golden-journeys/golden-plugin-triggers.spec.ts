import { execFile } from 'node:child_process'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { expect } from '@stablyai/playwright-test'
import { test } from '../desktop/electron-fixtures/orca-app'
import { waitForSessionReady } from '../desktop/renderer-probes/store'

// Material is fixed at window creation. A project-free profile also avoids setup prompts.
test.use({
  initialWindowMaterial: 'blur',
  orcaAppExtraEnv: { KARAS_BACKGROUND_LAUNCH: '1' },
  seedTestRepo: false
})

test('trigger batches deliver a single Bot Item and keep shadow traffic local @golden', async ({
  orcaPage: page,
  electronApp
}) => {
  const win = await electronApp.browserWindow(page)
  try {
    await win.evaluate((window) => window.setContentSize(1360, 900))
    await expect.poll(() => page.evaluate(() => [innerWidth, innerHeight])).toEqual([1360, 900])
  } finally {
    await win.dispose()
  }
  await waitForSessionReady(page)
  const botId = await page.evaluate(async () => {
    const state = window.__store!.getState()
    await state.updateSettings({
      uiLanguage: 'en',
      theme: 'dark',
      botsEnabled: true,
      showAutomationsButton: true
    })
    const response = await window.api.runtime.call({
      method: 'bots.create',
      params: { name: 'Review desk', agent: 'claude', takingOver: true }
    })
    if (!response.ok) {
      throw new Error(JSON.stringify(response))
    }
    const result = response.result
    if (
      !result ||
      typeof result !== 'object' ||
      !('bot' in result) ||
      !result.bot ||
      typeof result.bot !== 'object' ||
      !('id' in result.bot) ||
      typeof result.bot.id !== 'string'
    ) {
      throw new Error('Missing fixture bot')
    }
    state.openAutomationsPage()
    return result.bot.id
  })
  const dir = process.env.KARAS_TRIGGER_EVIDENCE_DIR
  const root = page.locator('html')
  const capture = async (name: string, theme: 'dark' | 'light') => {
    if (!dir) {
      return
    }
    await expect(root).toHaveClass(new RegExp(`\\b${theme}\\b`))
    await expect(root).toHaveAttribute(
      'data-window-material',
      process.platform === 'linux' ? 'translucent' : 'blur'
    )
    await expect(root).toHaveAttribute('data-window-chrome-translucent', 'true')
    await page.mouse.move(0, 0)
    await expect(page.locator('[data-workspace-board-moved-hint]')).toBeHidden({ timeout: 20_000 })
    await expect(page.locator('[data-setup-script-prompt-layer]')).toBeHidden()
    await page.screenshot({
      path: join(dir, `${name}.png`),
      animations: 'disabled',
      omitBackground: true,
      scale: 'css'
    })
  }
  const profile = await electronApp.evaluate(({ app }) => app.getPath('userData'))
  const cli = async (...args: string[]) => {
    const { stdout } = await promisify(execFile)(
      process.execPath,
      [join(process.cwd(), 'out', 'cli', 'index.js'), 'automations', 'triggers', ...args, '--json'],
      { env: { ...process.env, KARAS_USER_DATA_PATH: profile } }
    )
    return stdout
  }
  await page.getByTestId('automations-triggers').click()
  const schedule = page.getByTestId('trigger-builtin:schedule')
  const shadow = page.getByTestId('trigger-builtin:feishu-stream')
  await expect(schedule).toHaveAttribute('data-mode', 'schedule')
  const loop = page.getByTestId('trigger-builtin:loop')
  const github = page.getByTestId('trigger-builtin:github-stream')
  await expect(loop).toHaveAttribute('data-mode', 'loop')
  await expect(github).toHaveAttribute('data-mode', 'stream')
  await expect(shadow.getByTestId('trigger-enabled')).toHaveAttribute('aria-checked', 'false')
  const all = page.getByTestId('trigger-filter-all')
  await expect(all).toHaveText('All')
  await capture('sources', 'dark')
  if (dir) {
    await page.evaluate(() => window.__store!.getState().updateSettings({ theme: 'light' }))
    await capture('sources-light', 'light')
    await page.evaluate(() => window.__store!.getState().updateSettings({ uiLanguage: 'zh' }))
    await expect(all).toHaveText('全部')
    await expect(schedule.getByTestId('trigger-details')).toContainText(/\p{Script=Han}/u)
    await capture('sources-zh', 'light')
    await page.evaluate(() =>
      window.__store!.getState().updateSettings({ uiLanguage: 'en', theme: 'dark' })
    )
    await expect(all).toHaveText('All')
  }
  await page.getByTestId('trigger-filter-stream').click()
  await expect(schedule).toBeHidden()
  await expect(loop).toBeHidden()
  await expect(github).toBeVisible()
  await expect(shadow).toBeVisible()
  await all.click()
  await expect(loop).toBeVisible()
  await schedule.getByTestId('trigger-details').click()
  const advanced = schedule.getByTestId('trigger-advanced')
  const debounce = schedule.getByTestId('trigger-debounceMs')
  await expect(debounce).toBeHidden()
  await advanced.click()
  await expect(debounce).toBeVisible()
  await expect(debounce).toHaveValue('0.25')
  await debounce.fill('-1')
  await advanced.click()
  await expect(advanced).toHaveAttribute('aria-expanded', 'true')
  await debounce.fill('0.125')
  const unit = schedule.getByTestId('trigger-debounceMs-unit')
  await unit.click()
  await page.getByRole('option', { name: 'Minutes' }).click()
  await expect(debounce).toHaveValue('0.00208')
  await expect(page.getByRole('listbox')).toHaveCount(0)
  await unit.press('Enter')
  await page.getByRole('option', { name: 'Seconds' }).click()
  await expect(debounce).toHaveValue('0.125')
  await debounce.fill('0.25')
  await advanced.click()
  await expect(debounce).toBeHidden()
  await schedule.getByTestId('trigger-botId').click()
  await page.getByRole('option', { name: 'Review desk' }).click()
  await schedule.getByTestId('trigger-save').click()
  const enabled = schedule.getByTestId('trigger-enabled')
  await enabled.click()
  await expect(enabled).toHaveAttribute('aria-checked', 'true')
  await schedule.getByTestId('trigger-dry-run').click()
  const history = page.getByTestId('trigger-history')
  await expect(history.locator('[data-status="dry-run"]')).toContainText('Dry run')
  await schedule.getByTestId('trigger-test').click()
  const result = schedule.getByTestId('trigger-result')
  await expect(result).toHaveRole('status')
  await expect(result).toContainText('2 accepted · 1 duplicate')
  const delivered = history.locator('[data-status="delivered"]')
  await expect(delivered).toContainText('Delivered', { timeout: 20_000 })
  await expect(delivered).toContainText('2 events')
  await page.getByTestId('trigger-filter-schedule').click()
  await schedule.evaluate((element) =>
    element.scrollIntoView({ block: 'start', behavior: 'instant' })
  )
  await capture('binding', 'dark')
  await all.click()
  await enabled.click()
  await expect(enabled).toHaveAttribute('aria-checked', 'false')
  await expect(schedule.getByTestId('trigger-test')).toBeDisabled()
  await schedule.getByTestId('trigger-details').click()
  await shadow.getByTestId('trigger-enabled').click()
  await shadow.getByTestId('trigger-details').click()
  await shadow.getByTestId('trigger-test').click()
  const latest = history.getByRole('listitem').first()
  await expect(latest).toHaveAttribute('data-status', 'shadow')
  await expect(latest).toContainText('Shadow')
  await shadow.getByTestId('trigger-enabled').click()
  await expect(shadow.getByTestId('trigger-enabled')).toHaveAttribute('aria-checked', 'false')
  await shadow.getByTestId('trigger-details').click()
  await history.scrollIntoViewIfNeeded()
  await capture('history', 'dark')
  await expect(delivered).not.toContainText('test/live/')
  await delivered.getByRole('button').click()
  await expect(delivered).toContainText('test/live/')
  await expect(delivered).toContainText('Item ID')
  const items = await page.evaluate(async (id) => {
    const response = await window.api.runtime.call({
      method: 'bots.items.owner.list',
      params: { botId: id }
    })
    if (!response.ok) {
      throw new Error(JSON.stringify(response))
    }
    const result = response.result
    if (
      !result ||
      typeof result !== 'object' ||
      !('items' in result) ||
      !Array.isArray(result.items)
    ) {
      throw new Error('Missing items')
    }
    return result.items
  }, botId)
  expect(items).toEqual([
    expect.objectContaining({
      title: 'Daily review',
      status: 'planned',
      description: expect.stringContaining('"test":2')
    })
  ])
  expect(await cli('list')).toContain('builtin:loop')
  expect(await cli('health')).toContain('delivered')
  expect(await cli('test', 'builtin:schedule', '--key', 'preview')).toContain('2 accepted')
  expect(await cli('test', 'builtin:schedule', '--key', 'preview')).toContain('0 accepted')
})
