import { execFile } from 'node:child_process'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { expect } from '@stablyai/playwright-test'
import { test } from '../desktop/electron-fixtures/orca-app'
import { waitForSessionReady } from '../desktop/renderer-probes/store'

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
    await state.updateSettings({ uiLanguage: 'en', botsEnabled: true, showAutomationsButton: true })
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
  await expect(page.getByTestId('trigger-builtin:loop')).toHaveAttribute('data-mode', 'loop')
  await expect(page.getByTestId('trigger-builtin:github-stream')).toHaveAttribute(
    'data-mode',
    'stream'
  )
  await expect(shadow.getByTestId('trigger-enabled')).toHaveAttribute('aria-checked', 'false')
  if (dir) {
    await expect(page.getByText('Open the workspace board here or from More.').first()).toBeHidden({
      timeout: 20000
    })
    await page.screenshot({ path: join(dir, 'sources.png') })
  }
  await schedule.getByTestId('trigger-details').click()
  await schedule.getByTestId('trigger-botId').click()
  await page.getByRole('option', { name: 'Review desk' }).click()
  await schedule.getByTestId('trigger-save').click()
  const enabled = schedule.getByTestId('trigger-enabled')
  await enabled.click()
  await expect(enabled).toHaveAttribute('aria-checked', 'true')
  await schedule.getByTestId('trigger-dry-run').click()
  const history = page.getByTestId('trigger-history')
  await expect(history).toContainText('dry-run')
  await schedule.getByTestId('trigger-test').click()
  await expect(schedule.getByTestId('trigger-result')).toContainText('2 accepted · 1 duplicate')
  await expect(history).toContainText('delivered', { timeout: 20000 })
  await expect(history.getByRole('listitem').filter({ hasText: 'delivered' })).toContainText(
    'Events · 2'
  )
  if (dir) {
    await page.screenshot({ path: join(dir, 'binding.png') })
  }
  await enabled.click()
  await expect(enabled).toHaveAttribute('aria-checked', 'false')
  await expect(schedule.getByTestId('trigger-test')).toBeDisabled()
  await schedule.getByTestId('trigger-details').click()
  await shadow.getByTestId('trigger-enabled').click()
  await shadow.getByTestId('trigger-details').click()
  await shadow.getByTestId('trigger-test').click()
  await expect(history.getByRole('listitem').first()).toContainText('shadow')
  await shadow.getByTestId('trigger-enabled').click()
  await expect(shadow.getByTestId('trigger-enabled')).toHaveAttribute('aria-checked', 'false')
  await shadow.getByTestId('trigger-details').click()
  await history.scrollIntoViewIfNeeded()
  if (dir) {
    await page.screenshot({ path: join(dir, 'history.png') })
  }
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
