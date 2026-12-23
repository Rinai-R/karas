import { join } from 'node:path'
import { expect } from '@stablyai/playwright-test'
import { test } from '../desktop/electron-fixtures/orca-app'
import { waitForSessionReady } from '../desktop/renderer-probes/store'

test('@golden Bot-first settings keep navigation, provider search and installed plugins usable', async ({
  orcaPage: page,
  electronApp
}, info) => {
  await waitForSessionReady(page)
  const win = await electronApp.browserWindow(page)
  try {
    await win.evaluate((window) => window.setContentSize(1360, 900))
  } finally {
    await win.dispose()
  }
  await page.evaluate(async () => {
    const state = window.__store!.getState()
    await state.updateSettings({
      uiLanguage: 'en',
      theme: 'light',
      botsEnabled: true,
      pluginSystemEnabled: true
    })
    state.setSidebarOpen(true)
  })
  const capture = async (name: string) => {
    const filename = `${name}.png`
    const directory = process.env.KARAS_SETTINGS_EVIDENCE_DIR
    await page.screenshot({
      path: directory ? join(directory, filename) : info.outputPath(filename),
      animations: 'disabled'
    })
  }
  const sidebar = page.locator('[data-sidebar-content-shell]').first()
  const projects = sidebar.locator(
    '[data-sidebar-section-fold="projects"], [data-sidebar-section-fold="workspaces"]'
  )
  await expect(sidebar.getByRole('button', { name: 'Triggers', exact: true })).toBeVisible()
  await expect(projects).toHaveCount(0)
  await sidebar.locator('[data-sidebar-more]').click()
  await expect(page.getByRole('menuitem', { name: /^(Tasks|Workspace board)$/ })).toHaveCount(0)
  await page.getByRole('menuitem', { name: 'Show projects', exact: true }).click()
  await expect(projects).toBeVisible()
  await sidebar.getByRole('button', { name: 'Settings', exact: true }).click()
  const nav = page.locator('[data-settings-sidebar]')
  const headings = nav.locator('[data-settings-group] > h2')
  const en = [
    'Appearance & Interaction',
    'Chat & Terminal',
    'Collaboration & Connections',
    'System'
  ]
  await expect(headings).toHaveText(en)
  await expect(nav.locator('[data-settings-group] button')).toHaveText([
    'Appearance',
    'Notifications',
    'Shortcuts',
    'Chat & Agents',
    'Terminal',
    'Voice',
    'Bots & Triggers',
    'Connectors',
    'Remote Control',
    'Accounts & System'
  ])
  await expect(nav.getByText(/^(Tasks|Task Sources|Workspace board|Automations)$/i)).toHaveCount(0)
  const select = (name: string) => nav.getByRole('button', { name, exact: true }).click()
  const section = (id: string) => page.locator(`[data-settings-section="${id}"]`).first()
  const openPane = (pane: 'integrations' | 'plugins') =>
    page.evaluate(
      (target) => window.__store!.getState().openSettingsTarget({ pane: target, repoId: null }),
      pane
    )
  // Panes without a sidebar entry stay reachable from the features that own them and from search.
  for (const [pane, title] of [
    ['agents', 'Chat & Agents'],
    ['automations', 'Bots & Triggers'],
    ['accounts', 'Accounts & System'],
    ['updates', 'Accounts & System'],
    ['privacy', 'Accounts & System'],
    ['ssh', 'Remote Control'],
    ['orchestration', 'Chat & Agents'],
    ['computer-use', 'Chat & Agents'],
    ['input', 'Terminal']
  ] as const) {
    await page.evaluate(
      (target) => window.__store!.getState().openSettingsTarget({ pane: target, repoId: null }),
      pane
    )
    await expect(nav.locator('[aria-current="page"]')).toHaveText(title)
  }
  for (const id of [
    'general',
    'git',
    'browser',
    'orchestration',
    'computer-use',
    'artifacts'
  ] as const) {
    await page.evaluate(
      (target) => window.__store!.getState().openSettingsTarget({ pane: target, repoId: null }),
      id
    )
    await expect(section(id)).toBeVisible()
  }
  await select('Appearance')
  const appearance = section('appearance')
  await expect(appearance.getByText('Window', { exact: true })).toBeVisible()
  await expect(appearance.getByText('Fonts', { exact: true }).first()).toBeVisible()
  await appearance.getByRole('button', { name: 'Advanced', exact: true }).click()
  await expect(appearance.getByText(/^Turn off blur behind dialogs and menus/)).toBeVisible()
  await capture('en-light-appearance')
  await select('Terminal')
  await expect(section('terminal')).toBeVisible()
  await expect(section('terminal').getByText('Window material', { exact: true })).toHaveCount(0)
  await openPane('integrations')
  const provider = page.locator('#integrations-github')
  const expand = provider.locator('button[aria-expanded]').first()
  const issueSwitch = page.locator('#integrations-github-issue-search').getByRole('switch')
  const include = page.getByRole('switch', { name: /Include GitHub in issue search/ })
  await expect(include).toBeChecked()
  await expect(expand).toHaveAttribute('aria-expanded', 'false')
  const search = nav.locator('input').first()
  const findIssueSwitch = async (query: string, locale: string) => {
    const authenticated = () =>
      page.evaluate(() => window.__store!.getState().preflightStatus?.gh.authenticated)
    await expect.poll(authenticated).toEqual(expect.any(Boolean))
    const signedIn = await authenticated()
    await search.fill(query)
    const results = nav.getByRole('option')
    await expect(results.first()).toContainText('GitHub')
    await capture(`search-${locale}`)
    await search.press('Enter')
    const target = issueSwitch
    await expect(target).toBeFocused()
    await expect(target).toBeChecked()
    await expect(expand).toHaveAttribute('aria-expanded', 'false')
    await expect(page.getByRole('dialog')).toHaveCount(0)
    expect(await authenticated()).toBe(signedIn)
    await capture(`focus-${locale}`)
    await search.press('Escape')
  }
  await findIssueSwitch('Issue search', 'en')
  await include.click()
  await expect(include).not.toBeChecked()
  await expect
    .poll(() => page.evaluate(async () => (await window.api.settings.get()).visibleTaskProviders))
    .not.toContain('github')
  await expect(expand).toHaveAttribute('aria-expanded', 'false')
  await include.click()
  await expect(include).toBeChecked()
  await expect
    .poll(() => page.evaluate(async () => (await window.api.settings.get()).visibleTaskProviders))
    .toContain('github')
  await expand.click()
  await expect(expand).toHaveAttribute('aria-expanded', 'true')
  await capture('en-light-connectors')
  await openPane('plugins')
  await page.getByRole('tab', { name: /^Installed/ }).click()
  const key = await page
    .locator('li[data-plugin-key]')
    .filter({ has: page.locator('[role="switch"]:enabled[aria-checked="true"]') })
    .first()
    .getAttribute('data-plugin-key')
  const plugin = page.locator(`li[data-plugin-key="${key}"]`)
  const toggle = plugin.getByRole('switch').first()
  for (const next of [false, true]) {
    await expect(toggle).toBeEnabled()
    await toggle.click()
    await expect
      .poll(() =>
        page.evaluate(
          async (id) =>
            (await window.api.plugins.list()).find((item) => item.pluginKey === id)?.status,
          key
        )
      )
      .toMatch(next ? /^(idle|running)$/ : /^disabled$/)
    await expect(toggle).toBeChecked({ checked: next })
    await expect(page.locator('#plugin-detail-heading')).toHaveCount(0)
  }
  const dismiss = page.locator('[data-sonner-toast] [data-close-button]').first()
  if (await dismiss.isVisible()) {
    await dismiss.click()
  }
  await expect(page.locator('[data-sonner-toast]')).toHaveCount(0)
  await capture('en-light-plugins')
  await plugin.locator('[data-plugin-row-name]').click()
  await expect(page.locator('#plugin-detail-heading')).toBeVisible()
  await page.evaluate(() =>
    window.__store!.getState().openSettingsTarget({ pane: 'git', repoId: null })
  )
  await expect(section('git')).toBeVisible()
  await search.fill('Window material')
  await expect(nav.getByRole('option').first()).toContainText('Window material')
  await search.press('ArrowDown')
  await search.press('ArrowUp')
  await search.press('Enter')
  await expect(appearance).toBeVisible()
  await search.press('Escape')
  await expect(headings).toHaveText(en)
  await page.evaluate(async () => window.__store!.getState().updateSettings({ theme: 'dark' }))
  await expect(page.locator('html')).toHaveClass(/dark/)
  await capture('en-dark-appearance')
  await appearance.getByRole('combobox', { name: 'Language', exact: true }).click()
  await page.getByRole('option', { name: /中文（简体）/ }).click()
  await expect(headings).toHaveText(['外观与交互', '对话与终端', '协作与连接', '系统'])
  const editorFonts = appearance.getByRole('button', { name: /^编辑器/ })
  await editorFonts.click()
  await expect(editorFonts).toHaveAttribute('aria-expanded', 'true')
  await expect(appearance.getByText('编辑器字体', { exact: true })).toBeVisible()
  await expect(appearance.getByText(/^关闭对话框和菜单背后的模糊效果/)).toBeVisible()
  const opacity = appearance.getByText('窗口不透明度', { exact: true })
  await expect(opacity).toBeVisible()
  await opacity.scrollIntoViewIfNeeded()
  await capture('zh-dark-appearance')
  await openPane('integrations')
  await expect(page.getByRole('switch', { name: /在议题搜索中包含 GitHub/ })).toBeChecked()
  await capture('zh-dark-connectors')
  await findIssueSwitch('议题搜索', 'zh')
  for (const name of ['GitLab', 'Linear', 'Jira']) {
    const toggle = page.getByRole('switch', { name: `在议题搜索中包含 ${name}`, exact: true })
    await toggle.click()
    await expect(toggle).not.toBeChecked()
    await expect(toggle).toBeEnabled()
  }
  await findIssueSwitch('Issue search', 'zh-alias')
  const last = issueSwitch
  await expect(last).toBeDisabled()
  await last.press('Space')
  await expect(last).toBeChecked()
  expect(
    await page.evaluate(async () => (await window.api.settings.get()).visibleTaskProviders)
  ).toEqual(['github'])
  await page.evaluate(async () => window.__store!.getState().updateSettings({ theme: 'light' }))
  await expect(page.locator('html')).not.toHaveClass(/dark/)
  await select('Bot 与触发器')
  await expect(section('bots').getByRole('switch', { name: '显示触发器按钮' })).toBeChecked()
  await capture('zh-light-triggers')
})
