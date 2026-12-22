import { expect, type ElectronApplication, type Page } from '@stablyai/playwright-test'
import { forgePlugin, forgeTemplate, releasePlugin, triggerCommands } from './golden-trigger-cli'
import {
  captureTriggers,
  expectSeparateRunDots,
  pressWithoutMovement,
  sizeTriggerWindow,
  toggleInPlace
} from './golden-trigger-layout'
import { test } from '../desktop/electron-fixtures/orca-app'
import { createRestartSession } from '../desktop/electron-fixtures/orca-restart'
import { waitForSessionReady } from '../desktop/renderer-probes/store'

// Material is fixed at window creation. A project-free profile also avoids setup prompts.
test.use({
  initialWindowMaterial: 'blur',
  orcaAppExtraEnv: { KARAS_BACKGROUND_LAUNCH: '1' },
  orcaAppExtraArgs: process.env.KARAS_TRIGGER_SHOTS ? ['--force-device-scale-factor=2'] : [],
  seedTestRepo: false
})

async function prepareDesktop(page: Page, app: ElectronApplication) {
  await sizeTriggerWindow(app, page)
  await waitForSessionReady(page)
  return page.evaluate(async () => {
    const state = window.__store!.getState()
    await state.updateSettings({
      uiLanguage: 'en',
      theme: 'dark',
      botsEnabled: true,
      showAutomationsButton: true,
      showPluginsButton: true,
      windowChromeOpacity: 0.7,
      terminalBackgroundOpacity: 1,
      reduceVisualEffects: false
    })
    state.setSidebarOpen(true)
    state.setSidebarWidth(260)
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
    return result.bot.id
  })
}

async function openTriggers(page: Page, count = 4) {
  await page
    .locator('[data-contextual-tour-target="sidebar-navigation"]')
    .getByRole('button', { name: 'Triggers', exact: true })
    .click()
  await expect(page.getByRole('heading', { name: 'Triggers', exact: true })).toHaveCount(1)
  await expect(page.getByTestId('trigger-filter-all')).toHaveText(new RegExp(`^All\\s*${count}$`))
  const inspector = page.getByTestId('trigger-inspector')
  await expect(inspector).toBeVisible()
  return inspector
}

async function botItems(page: Page, botId: string) {
  return page.evaluate(async (id) => {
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
}

test('trigger batches deliver a single Bot Item and keep shadow traffic local @golden', async ({
  orcaPage: page,
  electronApp
}) => {
  const botId = await prepareDesktop(page, electronApp)
  const { cli } = await triggerCommands(electronApp)
  const inspector = await openTriggers(page)
  const schedule = page.getByTestId('trigger-builtin:schedule')
  const shadow = page.getByTestId('trigger-builtin:feishu-stream')
  await expect(schedule).toHaveAttribute('data-mode', 'schedule')
  const loop = page.getByTestId('trigger-builtin:loop')
  const github = page.getByTestId('trigger-builtin:github-stream')
  await expect(loop).toHaveAttribute('data-mode', 'loop')
  await expect(github).toHaveAttribute('data-mode', 'stream')
  await expect(shadow.getByTestId('trigger-enabled')).toHaveAttribute('aria-checked', 'false')
  const all = page.getByTestId('trigger-filter-all')
  const refresh = page.locator('[data-rail-page-refresh]')
  await expect(refresh).toBeInViewport({ ratio: 1 })
  await expect(inspector).toHaveAttribute('data-source', 'builtin:schedule')
  await expect(inspector.getByTestId('trigger-delete')).toHaveCount(0)
  await captureTriggers(page, 'empty-dark', 'dark')
  await page.getByTestId('trigger-inspector-toggle').click()
  await expect(inspector).toBeHidden()
  await page.getByTestId('trigger-inspector-toggle').click()
  await expect(inspector).toBeVisible()
  await page.getByTestId('trigger-filter-stream').click()
  await expect(schedule).toBeHidden()
  await expect(loop).toBeHidden()
  await expect(github).toBeVisible()
  await expect(shadow).toBeVisible()
  await all.click()
  await expect(loop).toBeVisible()
  await schedule.getByTestId('trigger-details').click()
  await expect(inspector).toHaveAttribute('data-source', 'builtin:schedule')
  const advanced = inspector.getByTestId('trigger-advanced')
  const debounce = inspector.getByTestId('trigger-debounceMs')
  await expect(debounce).toBeHidden()
  await advanced.click()
  await expect(debounce).toBeVisible()
  await expect(debounce).toHaveValue('0.25')
  await debounce.fill('-1')
  await advanced.click()
  await expect(advanced).toHaveAttribute('aria-expanded', 'true')
  await debounce.fill('0.125')
  const unit = inspector.getByTestId('trigger-debounceMs-unit')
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
  await inspector.getByTestId('trigger-botId').click()
  await page.getByRole('option', { name: 'Review desk' }).click()
  await inspector.getByTestId('trigger-save').click()
  await expect(schedule).toContainText('Review desk')
  const enabled = schedule.getByTestId('trigger-enabled')
  const inspectorSwitch = inspector.getByTestId('trigger-enabled')
  await toggleInPlace(page, enabled, true)
  await expect(inspectorSwitch).toHaveAttribute('aria-checked', 'true')
  await inspector.getByTestId('trigger-dry-run').click()
  const history = page.getByTestId('trigger-history')
  await expect(history.locator('li[data-status="dry-run"]')).toContainText('Dry run')
  expect(await botItems(page, botId)).toEqual([])
  await inspector.getByTestId('trigger-test').click()
  const result = inspector.getByTestId('trigger-result')
  await expect(result).toHaveRole('status')
  await expect(result).toContainText('2 accepted · 1 duplicate')
  const delivered = history.locator('li[data-status="delivered"][data-source="builtin:schedule"]')
  await expect(delivered).toContainText('Delivered', { timeout: 20_000 })
  await expect(result).toContainText('2 accepted · 1 duplicate')
  await expect(delivered).not.toContainText('test/live/')
  await page.mouse.move(0, 0)
  await expectSeparateRunDots(electronApp, page, history)
  const row = delivered.getByRole('button')
  await expect(row.getByTestId('trigger-history-dot')).toBeVisible()
  await pressWithoutMovement(page, row)
  await expect(row).toHaveAttribute('aria-expanded', 'true')
  await expect(delivered).toContainText('test/live/')
  await expect(delivered).toContainText('2 events')
  await expect(delivered).toContainText('Item ID')
  const delivery = (await cli('health')).history.find((run) => run.status === 'delivered')
  if (!delivery?.detail) {
    throw new Error('Missing delivered Bot Item ID')
  }
  await expect(delivered).toContainText(delivery.detail)
  await captureTriggers(page, 'run-expanded', 'dark')
  await row.click()
  await expect(row).toHaveAttribute('aria-expanded', 'false')
  await expect(delivered.getByText('Item ID')).toBeHidden()
  await page.evaluate(() => window.__store!.getState().updateSettings({ uiLanguage: 'zh' }))
  await expect(all).toHaveText(/全部\s*4/)
  await expect(schedule.getByTestId('trigger-details')).toContainText(/\p{Script=Han}/u)
  await expect(refresh).toBeInViewport({ ratio: 1 })
  await captureTriggers(page, 'dark-zh', 'dark')
  await page.evaluate(() => window.__store!.getState().updateSettings({ theme: 'light' }))
  await captureTriggers(page, 'light-zh', 'light')
  await page.evaluate(() =>
    window.__store!.getState().updateSettings({ uiLanguage: 'en', theme: 'dark' })
  )
  await expect(all).toHaveText(/All\s*4/)
  await toggleInPlace(page, inspectorSwitch, false)
  await expect(enabled).toHaveAttribute('aria-checked', 'false')
  await expect(inspector.getByTestId('trigger-test')).toBeDisabled()
  await shadow.getByTestId('trigger-details').click()
  await expect(inspector).toHaveAttribute('data-source', 'builtin:feishu-stream')
  await shadow.getByTestId('trigger-enabled').click()
  await inspector.getByTestId('trigger-test').click()
  const latest = history.getByRole('listitem').first()
  await expect(latest).toHaveAttribute('data-status', 'shadow')
  await expect(latest).toContainText('Shadow')
  await shadow.getByTestId('trigger-enabled').click()
  await expect(shadow.getByTestId('trigger-enabled')).toHaveAttribute('aria-checked', 'false')
  const scope = page.getByTestId('trigger-run-scope')
  await scope.click()
  await page.getByRole('option', { name: 'Selected only' }).click()
  await expect(delivered).toBeHidden()
  await expect(latest).toHaveAttribute('data-source', 'builtin:feishu-stream')
  await scope.click()
  await page.getByRole('option', { name: 'All triggers' }).click()
  await expect(delivered).toBeVisible()
  const items = await botItems(page, botId)
  expect(items).toEqual([
    expect.objectContaining({
      uid: delivery.detail,
      title: 'Daily review',
      status: 'planned',
      description: expect.stringContaining('"test":2')
    })
  ])
  expect((await cli('list')).sources).toContainEqual(
    expect.objectContaining({ id: 'builtin:loop' })
  )
  expect((await cli('test', 'builtin:schedule', '--key', 'preview')).result).toContain('2 accepted')
  expect((await cli('test', 'builtin:schedule', '--key', 'preview')).result).toContain('0 accepted')

  for (const { patch, valid } of [
    { patch: { repository: '-bad/app', prNumber: 1 }, valid: false },
    { patch: { repository: 'acme/app', prNumber: 2_147_483_648 }, valid: false },
    { patch: { repository: 'acme/.github', prNumber: 1 }, valid: true }
  ]) {
    const rpc = await page.evaluate(
      (patch) =>
        window.api.runtime.call({
          method: 'automation.triggers',
          params: { op: 'configure', id: 'builtin:loop', patch }
        }),
      patch
    )
    const configure = cli(
      'configure',
      'builtin:loop',
      '--repo',
      patch.repository,
      '--pr',
      String(patch.prNumber)
    )
    const watch = `${patch.repository}#${patch.prNumber}`
    if (valid) {
      const sources = expect.arrayContaining([
        expect.objectContaining({ id: 'builtin:loop', config: expect.objectContaining(patch) })
      ])
      expect.soft(rpc, `RPC accepts ${watch}`).toMatchObject({ ok: true, result: { sources } })
      await expect.soft(configure, `CLI accepts ${watch}`).resolves.toMatchObject({ sources })
    } else {
      expect
        .soft(rpc, `RPC rejects ${watch}`)
        .toMatchObject({ ok: false, error: { code: 'invalid_argument' } })
      await expect.soft(configure, `CLI rejects ${watch}`).rejects.toMatchObject({
        code: expect.any(Number),
        stdout: expect.stringMatching(/"code":\s*"invalid_argument"/)
      })
    }
  }

  const id = 'builtin:schedule'
  await cli(
    'configure',
    id,
    '--bot',
    botId,
    '--enabled',
    '--debounce-ms',
    '60000',
    '--max-wait-ms',
    '60000'
  )
  const queued = await cli('test', id, '--key', 'prompt-edit', '--deliver')
  const pending = queued.history.find((entry) => entry.convKey === 'test/live/prompt-edit')
  expect.soft(pending).toMatchObject({ source: id, status: 'pending', count: 2 })
  const prompt = 'Review again'
  const edited = await cli('configure', id, '--prompt', prompt)
  expect
    .soft(edited.sources.find((source) => source.id === id)?.config)
    .toMatchObject({ botId, prompt, enabled: true })
  expect.soft(edited.history, 'Prompt edits preserve the pending batch').toContainEqual(pending)
  await cli('configure', id, '--disabled')

  for (const [entry, search] of [
    ['trigger-legacy', 'Search automations'],
    ['trigger-runs', 'Search runs']
  ]) {
    await page.getByTestId('trigger-menu').click()
    await page.getByTestId(entry).click()
    await expect(page.getByRole('textbox', { name: search })).toBeVisible()
    await page.getByTestId('automations-triggers').click()
    await expect(schedule).toBeVisible()
    await expect(delivered).toBeVisible()
  }
})

test('a worker plugin exposes independent trigger instances to desktop and CLI @golden', async ({
  orcaPage: page,
  electronApp
}) => {
  const botId = await prepareDesktop(page, electronApp)
  const { cli, loadForge, unloadForge } = await triggerCommands(electronApp)
  await loadForge()
  const catalog = await cli('templates')
  expect(catalog.templates?.find(({ id }) => id === forgeTemplate)).toMatchObject({
    pluginId: forgePlugin,
    pluginVersion: '1.0.0',
    mode: 'stream',
    eventTypes: expect.arrayContaining(['merge_request.updated']),
    configFields: expect.arrayContaining([
      expect.objectContaining({ key: 'baseUrl', type: 'url', required: true }),
      expect.objectContaining({ key: 'repo', type: 'repo', required: true }),
      expect.objectContaining({ key: 'token', type: 'secretRef' })
    ])
  })
  const inspector = await openTriggers(page)
  const add = page.getByTestId('trigger-add')
  await add.click()
  const picker = page.getByRole('dialog')
  await expect(picker.getByText('Built-in engine', { exact: true })).toBeVisible()
  await expect(picker.getByText('Installed plugins', { exact: true })).toBeVisible()
  for (const template of [
    'builtin:schedule',
    'builtin:loop',
    'builtin:github-stream',
    'builtin:feishu-stream',
    `${forgePlugin}:webhook`
  ]) {
    await expect(picker.getByTestId(`trigger-template-${template}`)).toBeVisible()
  }
  const forge = picker.getByTestId(`trigger-template-${forgeTemplate}`)
  await expect(forge).toContainText('Git forge merge requests')
  await captureTriggers(page, 'new-trigger', 'dark')
  await forge.click()
  await expect(picker).toBeHidden()
  const name = inspector.getByTestId('trigger-name')
  const repo = inspector.getByTestId('trigger-plugin-repo')
  const baseUrl = inspector.getByTestId('trigger-plugin-baseUrl')
  const save = inspector.getByTestId('trigger-save')
  await expect(name).toBeFocused()
  await expect(baseUrl).toHaveValue('https://git.example.com')
  await expect(repo).toHaveValue('acme/service')
  await expect(inspector.getByTestId('trigger-plugin-token')).toBeVisible()
  await expect(inspector).toContainText('1.0.0')
  const first = await inspector.getAttribute('data-source')
  if (!first) {
    throw new Error('Expected the new trigger to be selected')
  }
  const firstRow = page.getByTestId(`trigger-${first}`)
  await name.fill('Deployment reviews')
  await repo.fill('invalid')
  await expect(repo).toHaveAttribute('aria-invalid', 'true')
  await expect(save).toBeDisabled()
  await repo.fill('ops/deploy-scripts')
  const requestState = inspector.getByTestId('trigger-plugin-state')
  await requestState.click()
  await page.getByRole('option', { name: 'Open', exact: true }).click()
  await save.click()
  await expect(firstRow).toContainText('Deployment reviews')
  await name.fill('Unpublished name')
  await inspector.getByTestId('trigger-discard').click()
  await expect(name).toHaveValue('Deployment reviews')
  await expect(page.getByTestId('trigger-filter-stream')).toHaveText(/Streams\s*3/)
  await captureTriggers(page, 'plugin-inspector', 'dark')

  const created = await cli(
    'create',
    '--template',
    forgeTemplate,
    '--name',
    'Service',
    '--disabled',
    '--config',
    JSON.stringify({ baseUrl: 'https://git.example.com', repo: 'acme/service' })
  )
  const second = created.createdId
  if (!second) {
    throw new Error('CLI did not return the created trigger ID')
  }
  expect(second).not.toBe(first)
  expect(created.sources.find(({ id }) => id === second)).toMatchObject({
    templateId: forgeTemplate,
    name: 'Service',
    enabled: false,
    config: { pluginConfig: { repo: 'acme/service' } }
  })
  await cli(
    'configure',
    second,
    '--name',
    'Platform reviews',
    '--config',
    JSON.stringify({ baseUrl: 'https://git.example.com', repo: 'acme/platform' })
  )
  const instances = (await cli('list')).sources.filter(
    ({ templateId }) => templateId === forgeTemplate
  )
  expect(instances).toHaveLength(2)
  expect(instances.find(({ id }) => id === first)).toMatchObject({
    name: 'Deployment reviews',
    config: { pluginConfig: { repo: 'ops/deploy-scripts', state: 'opened' } }
  })
  expect(instances.find(({ id }) => id === second)).toMatchObject({
    name: 'Platform reviews',
    config: { pluginConfig: { repo: 'acme/platform' } }
  })
  expect((await cli('test', second, '--key', 'forge', '--dry-run')).result).toContain('2 accepted')
  await expect
    .poll(async () => (await cli('health')).history.find((run) => run.source === second)?.status)
    .toBe('dry-run')
  await page.locator('[data-rail-page-refresh]').click()
  const secondRow = page.getByTestId(`trigger-${second}`)
  await expect(secondRow).toContainText('Platform reviews')
  await secondRow.getByTestId('trigger-details').click()
  await expect(repo).toHaveValue('acme/platform')
  await expect(requestState).toContainText('All')
  await firstRow.getByTestId('trigger-details').click()
  await expect(repo).toHaveValue('ops/deploy-scripts')
  await expect(requestState).toContainText('Open')
  const remove = inspector.getByTestId('trigger-delete')
  const confirm = page.getByTestId('trigger-confirm-delete')
  await remove.click()
  await expect(confirm).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(confirm).toBeHidden()
  await expect(firstRow).toBeVisible()
  await remove.click()
  await confirm.click()
  await expect(firstRow).toHaveCount(0)
  await expect(secondRow).toBeVisible()
  expect((await cli('list')).sources.map(({ id }) => id)).not.toContain(first)
  await cli('delete', second)
  await page.locator('[data-rail-page-refresh]').click()
  await expect(secondRow).toHaveCount(0)
  await expect(page.getByTestId('trigger-filter-all')).toHaveText(/All\s*4/)

  // The pull template stays disabled. Only the bundled worker's local webhook handles this payload.
  const webhook = await cli(
    'create',
    '--template',
    `${forgePlugin}:webhook`,
    '--enabled',
    '--config',
    JSON.stringify({ repo: 'acme/service' })
  )
  const updatedAt = '2026-01-02T03:04:05Z'
  const sendWebhook = () =>
    page.evaluate(
      ({ pluginKey, updatedAt }) =>
        window.api.plugins.invokeCommand({
          pluginKey,
          commandId: 'receive-webhook',
          args: {
            object_kind: 'merge_request',
            project: { path_with_namespace: 'acme/service' },
            object_attributes: { iid: 7, updated_at: updatedAt, title: 'Review' }
          }
        }),
      { pluginKey: forgePlugin, updatedAt }
    )
  await expect.poll(sendWebhook).toMatchObject({ subscriptions: 1 })
  await expect
    .poll(async () => (await cli('health')).history)
    .toContainEqual(
      expect.objectContaining({
        source: webhook.createdId,
        convKey: 'acme/service!7',
        status: 'shadow'
      })
    )
  expect((await cli('list')).sources.find(({ id }) => id === webhook.createdId)).toMatchObject({
    enabled: true,
    cursor: `acme/service!7/${updatedAt}`
  })
  expect(await botItems(page, botId)).toEqual([])
  await unloadForge()
  expect((await cli('templates')).templates?.map(({ id }) => id)).not.toContain(forgeTemplate)
  await page.locator('[data-rail-page-refresh]').click()
  await add.click()
  await expect(picker.getByTestId('trigger-template-builtin:schedule')).toBeVisible()
  await expect(forge).toHaveCount(0)
  await picker.getByTestId('trigger-manage-plugins').click()
  await expect(page.locator('[data-app-view]')).toHaveAttribute('data-app-view', 'plugins')
})

test('plugin loops reject PR conditions and pull triggers keep their default interval @golden', async ({
  orcaPage: page,
  electronApp
}) => {
  await prepareDesktop(page, electronApp)
  const { cli, loadReleaseMonitor } = await triggerCommands(electronApp)
  await loadReleaseMonitor('1.0.0')
  const inspector = await openTriggers(page)
  const repository = inspector.getByTestId('trigger-repository')
  const pr = inspector.getByTestId('trigger-prNumber')
  const condition = inspector.getByText(/when the pull request closes/i)
  await page.getByTestId('trigger-builtin:loop').getByTestId('trigger-details').click()
  await expect(repository).toBeVisible()
  await expect(pr).toBeVisible()
  await expect(condition).toBeVisible()

  const add = page.getByTestId('trigger-add')
  await add.click()
  await page.getByTestId(`trigger-template-${releasePlugin}:watch`).click()
  await expect(inspector.getByTestId('trigger-maxRounds')).toHaveValue('8')
  await expect(repository).toHaveCount(0)
  await expect(pr).toHaveCount(0)
  await expect(condition).toHaveCount(0)
  const loop = await inspector.getAttribute('data-source')
  if (!loop) {
    throw new Error('Missing plugin loop ID')
  }
  await expect(
    cli('configure', loop, '--repo', 'acme/service', '--pr', '24', '--enabled')
  ).rejects.toMatchObject({
    code: expect.any(Number),
    stdout: expect.stringContaining('Only builtin:loop supports --repo and --pr watches')
  })
  const rejected = (await cli('list')).sources.find(({ id }) => id === loop)
  expect(rejected).toMatchObject({ templateId: `${releasePlugin}:watch`, enabled: false })
  expect(rejected?.config).not.toHaveProperty('repository')
  expect(rejected?.config).not.toHaveProperty('prNumber')

  await add.click()
  await page.getByTestId(`trigger-template-${releasePlugin}:updates`).click()
  await expect(inspector.getByTestId('trigger-plugin-repo')).toHaveValue('acme/service')
  const pull = await inspector.getAttribute('data-source')
  const row = page.getByTestId(`trigger-${pull}`)
  const name = inspector.getByTestId('trigger-name')
  await name.fill('Release checks')
  await inspector.getByTestId('trigger-save').click()
  await expect(row).toContainText('Release checks')
  await page.getByTestId(`trigger-${loop}`).getByTestId('trigger-details').click()
  await expect(inspector).toHaveAttribute('data-source', loop)
  await row.getByTestId('trigger-details').click()
  await expect(name).toHaveValue('Release checks')
  await expect(inspector.getByTestId('trigger-intervalMs')).toHaveValue('1')
  await expect(inspector.getByTestId('trigger-intervalMs-unit')).toHaveText('min')
  const renamed = (await cli('list')).sources.find(({ id }) => id === pull)
  expect(renamed?.name).toBe('Release checks')
  expect(renamed?.config.intervalMs).toBeUndefined()
})

test('a repaired plugin trigger keeps the new fields across an app restart @golden', async ({
  orcaAppExtraEnv
}, testInfo) => {
  test.setTimeout(180_000)
  const session = createRestartSession(testInfo, orcaAppExtraEnv)
  let app: ElectronApplication | undefined
  try {
    const first = await session.launch()
    app = first.app
    await prepareDesktop(first.page, app)
    const { cli, loadReleaseMonitor } = await triggerCommands(app)
    await loadReleaseMonitor('1.0.0')
    const { createdId } = await cli(
      'create',
      '--template',
      `${releasePlugin}:updates`,
      '--name',
      'Stable releases',
      '--disabled',
      '--config',
      JSON.stringify({ repo: 'acme/platform', branch: 'stable' })
    )
    const inspector = await openTriggers(first.page, 5)
    const row = first.page.getByTestId(`trigger-${createdId}`)
    await row.getByTestId('trigger-details').click()
    const repo = inspector.getByTestId('trigger-plugin-repo')
    await expect(repo).toHaveValue('acme/platform')

    await loadReleaseMonitor('2.0.0')
    await first.page.locator('[data-rail-page-refresh]').click()
    const project = inspector.getByTestId('trigger-plugin-project')
    await expect(project).toHaveValue('')
    await expect(repo).toHaveCount(0)
    await expect(inspector.getByTestId('trigger-plugin-branch')).toHaveValue('stable')
    await project.fill('platform')
    await inspector.getByTestId('trigger-save').click()
    await expect(inspector.getByTestId('trigger-discard')).toHaveCount(0)
    await expect(inspector.getByRole('alert')).toHaveCount(0)

    // Leave the workspace before quitting so the next launch opens it from the sidebar.
    await first.page
      .locator('[data-contextual-tour-target="sidebar-navigation"]')
      .getByRole('button', { name: 'Plugins', exact: true })
      .click()
    await expect(first.page.locator('[data-app-view]')).toHaveAttribute('data-app-view', 'plugins')
    await session.close(app)
    app = undefined
    const second = await session.launch()
    app = second.app
    await sizeTriggerWindow(app, second.page)
    await waitForSessionReady(second.page)
    const restored = await openTriggers(second.page, 5)
    await second.page.getByTestId(`trigger-${createdId}`).getByTestId('trigger-details').click()
    await expect(restored.getByTestId('trigger-name')).toHaveValue('Stable releases')
    await expect(restored.getByTestId('trigger-plugin-project')).toHaveValue('platform')
    await expect(restored.getByTestId('trigger-plugin-branch')).toHaveValue('stable')
    await expect(restored.getByTestId('trigger-plugin-repo')).toHaveCount(0)
    await expect(restored.getByRole('alert')).toHaveCount(0)
    const restarted = await triggerCommands(app)
    const source = (await restarted.cli('list')).sources.find(({ id }) => id === createdId)
    expect(source).toMatchObject({ pluginVersion: '2.0.0', enabled: false, health: 'disabled' })
    expect(source?.config.pluginConfig).toEqual({ project: 'platform', branch: 'stable' })
  } finally {
    await session.dispose(app)
  }
})
