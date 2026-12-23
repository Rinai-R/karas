import { expect, type ElectronApplication, type Page } from '@stablyai/playwright-test'
import { test } from '../desktop/electron-fixtures/orca-app'
import { ensureTerminalVisible, waitForSessionReady } from '../desktop/renderer-probes/store'

// Read the composited renderer, before macOS blends it with the desktop. The modal
// alpha excludes labels, selection highlights and dividers without fixed sample points.
async function surfaceAlphas(app: ElectronApplication, page: Page) {
  const win = await app.browserWindow(page)
  try {
    return await win.evaluate(async (window) => {
      const image = await window.webContents.capturePage()
      const { width, height } = image.getSize()
      const pixels = image.toBitmap()
      const mode = (from: number, to: number) => {
        const counts = new Uint32Array(256)
        for (let y = Math.floor(height / 8); y < height * 0.9; y += 4) {
          for (let x = Math.floor(width * from); x < width * to; x += 4) {
            counts[pixels[(y * width + x) * 4 + 3]]++
          }
        }
        return counts.indexOf(Math.max(...counts))
      }
      // Sample the page gutter, clear of the phone preview and opaque settings cards.
      return { sidebar: mode(0.02, 0.16), canvas: mode(0.21, 0.25) }
    })
  } finally {
    await win.dispose()
  }
}

test.use({ initialWindowMaterial: 'blur' })

test('workspace shortcuts follow visible bots and include projects only when shown', async ({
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
  const sidebar = page.locator('[data-sidebar-content-shell]').first()
  const more = sidebar.locator('[data-sidebar-more]')
  const active = () => page.evaluate(() => window.__store!.getState().activeWorkspaceKey)
  await page.evaluate(async () => {
    const state = window.__store!.getState()
    await state.updateSettings({ uiLanguage: 'en', botsEnabled: true })
    state.setSidebarOpen(true)
    for (const name of ['Test Alpha', 'Test Beta']) {
      const result = await window.api.runtime.call({
        method: 'bots.create',
        params: { name, agent: 'claude' }
      })
      if (!result.ok) {
        throw new Error(JSON.stringify(result))
      }
    }
  })
  const rows = sidebar.locator('[data-bot-sidebar-entry]').filter({ hasText: /Test (Alpha|Beta)/ })
  await expect(rows).toHaveCount(2)
  const openBot = async (index: number) => {
    const previous = await active()
    await rows
      .nth(index)
      .getByText(/Test (Alpha|Beta)/)
      .first()
      .click()
    await expect.poll(active).not.toBe(previous)
    await expect.poll(active).toMatch(/^folder:/)
    return active()
  }
  const second = await openBot(1)
  const first = await openBot(0)
  const cycle = async (direction: 'Up' | 'Down') => {
    await more.focus()
    await page.keyboard.press(`ControlOrMeta+Shift+Arrow${direction}`)
  }
  for (const direction of ['Down', 'Up'] as const) {
    await cycle(direction)
    await expect.poll(active).toBe(second)
    await cycle(direction)
    await expect.poll(active).toBe(first)
  }
  await page.screenshot({ path: info.outputPath('cycle-hidden.png'), animations: 'disabled' })
  await more.click()
  await page.getByRole('menuitem', { name: 'Show projects', exact: true }).click()
  await expect(
    sidebar.locator(
      '[data-sidebar-section-fold="projects"], [data-sidebar-section-fold="workspaces"]'
    )
  ).toBeVisible()
  await cycle('Down')
  await expect.poll(active).toBe(second)
  await cycle('Down')
  await expect.poll(active).toMatch(/^worktree:/)
  await page.screenshot({ path: info.outputPath('cycle-shown.png'), animations: 'disabled' })
  await cycle('Up')
  await expect.poll(active).toBe(second)
})

test('Bot and tool pages keep a single sidebar and glass surface', async ({
  orcaPage: page,
  electronApp
}, info) => {
  await waitForSessionReady(page)
  // Page.setViewportSize pins the renderer independently of the native glass window.
  const resizeWindow = async (width: number, height: number) => {
    const win = await electronApp.browserWindow(page)
    try {
      const size = await win.evaluate(
        (window, target) => {
          window.setContentSize(target.width, target.height)
          return window.getContentSize()
        },
        { width, height }
      )
      await expect
        .poll(() =>
          page.locator('.app-shell-frame').evaluate((shell) => {
            const { right, bottom } = shell.getBoundingClientRect()
            return [Math.round(right), Math.round(bottom)]
          })
        )
        .toEqual(size)
    } finally {
      await win.dispose()
    }
  }
  await resizeWindow(1440, 900)
  const errors: string[] = []
  page.setDefaultTimeout(10000)
  page.on('pageerror', (error) => errors.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') {
      errors.push(message.text())
    }
  })
  await page.evaluate(async () => {
    const state = window.__store!.getState()
    await state.updateSettings({
      uiLanguage: 'en',
      botsEnabled: true,
      showAutomationsButton: true,
      showMobileButton: true,
      showSkillsButton: true,
      showPluginsButton: true,
      showArtifactsButton: true,
      experimentalAppRail: true,
      windowMaterial: 'blur',
      windowChromeOpacity: 0.7,
      terminalBackgroundOpacity: 0.55,
      reduceVisualEffects: false
    })
    state.setSidebarOpen(true)
    state.setSidebarWidth(280)
    const result = await window.api.runtime.call({
      method: 'bots.create',
      params: { name: 'Glass Raven', agent: 'claude' }
    })
    if (!result.ok) {
      throw new Error(JSON.stringify(result))
    }
  })
  if (process.platform === 'darwin') {
    const labels = await electronApp.evaluate(({ Menu }) => {
      const flatten = (menu: Electron.Menu): string[] =>
        menu.items.flatMap((item) => [item.label, ...(item.submenu ? flatten(item.submenu) : [])])
      return flatten(Menu.getApplicationMenu()!)
    })
    expect(labels).toContain('Show Status Bar')
    expect(labels).toContain('Show Triggers Button')
    expect(labels).not.toContain('Show Tasks Button')
    expect(labels).not.toContain('Show Titlebar App Name')
    const controls = page.locator('.titlebar-left:visible')
    await expect(controls).not.toContainText('Karas')
    const centers = await controls.locator('button:visible').evaluateAll((buttons) =>
      buttons.map((button) => {
        const rect = button.getBoundingClientRect()
        return rect.y + rect.height / 2
      })
    )
    expect(centers).toHaveLength(3)
    expect(new Set(centers).size).toBe(1)
  }
  const frame = page.locator('[data-app-view]')
  const sidebar = page.locator('[data-sidebar-content-shell]').first()
  const nav = sidebar.locator('[data-contextual-tour-target="sidebar-navigation"]')
  const bot = sidebar.getByText(/^(?:Unread:\s*)?Glass Raven$/).first()
  const activity = /^(Activity|Activity inbox|活动|活动收件箱)$/i
  const capture = async (name: string) => {
    await expect(page.locator('[data-app-rail-item]')).toHaveCount(0)
    await expect(sidebar.getByText(activity)).toHaveCount(0)
    await expect(page.locator('[role=menu]').getByText(activity)).toHaveCount(0)
    const bounds = await sidebar.boundingBox()
    expect(bounds?.x).toBe(0)
    expect(bounds?.width).toBe(280)
    expect(
      (await page.locator('[data-workspace-shell-content]').boundingBox())?.x
    ).toBeLessThanOrEqual(281)
    await expect(page.locator('.app-shell-frame > div > .titlebar:visible')).toHaveCount(0)
    await page.screenshot({
      path: info.outputPath(`${name}.png`),
      animations: 'disabled',
      omitBackground: true
    })
  }
  const checkGlass = async (view: string) => {
    if (process.platform !== 'darwin') {
      return
    }
    for (const [opacity, alpha] of [
      [0.25, 64],
      [1, 255],
      [0.55, 140]
    ] as const) {
      await page.evaluate(
        (value) => window.__store!.getState().updateSettings({ terminalBackgroundOpacity: value }),
        opacity
      )
      await expect
        .poll(() => surfaceAlphas(electronApp, page), {
          message: `${view} at ${opacity}`
        })
        .toEqual({ sidebar: 178, canvas: alpha })
    }
  }
  await ensureTerminalVisible(page)
  await expect(page.locator('.xterm:visible').first()).toBeVisible()
  const checkNavigation = async () => {
    await expect(nav.getByRole('button').first()).toHaveAccessibleName('Search and commands')
    await expect(nav.getByRole('button', { name: 'New chat', exact: true })).toHaveCount(0)
  }
  await checkNavigation()
  await checkGlass('pty')
  await bot.click()
  await expect(page.locator('[data-native-chat-root]:visible').first()).toBeVisible()
  if (process.platform === 'darwin') {
    await expect(page.locator('html')).toHaveAttribute('data-window-material', 'blur')
  }
  const botEntry = sidebar.locator('[data-bot-sidebar-entry]').filter({ hasText: 'Glass Raven' })
  const botRow = botEntry.locator('[data-worktree-card-surface]').first()
  const more = nav.locator('[data-sidebar-more]')
  for (const width of [220, 280]) {
    await page.evaluate((value) => window.__store!.getState().setSidebarWidth(value), width)
    await expect(sidebar).toHaveCSS('width', `${width}px`)
    const menuBox = await more.boundingBox()
    const botBox = await botRow.boundingBox()
    expect(menuBox).toMatchObject({ x: 16, width: width - 32 })
    expect(botBox).toMatchObject({ x: 16, width: width - 32 })
  }
  await resizeWindow(1200, 740)
  await resizeWindow(1291, 874)
  await resizeWindow(1440, 900)
  await checkNavigation()
  await capture('bot')
  await checkGlass('bot')
  if (process.platform === 'darwin') {
    await page.evaluate(() => {
      const state = window.__store!.getState()
      state.setRightSidebarOpen(true)
      state.setRightSidebarTab('bot-activity')
    })
    const panel = page.locator('[data-right-sidebar-panel-column]:visible')
    const header = panel.locator('[data-bot-panel-sticky-header]')
    await expect(header).toBeVisible()
    const win = await electronApp.browserWindow(page)
    try {
      // Sample the empty gutter next to the resize seam. The tab strip, resting
      // Bot header and list must each show a single layer of 70% glass.
      const sampleJunction = async () => {
        const column = (await panel.boundingBox())!
        const row = (await header.boundingBox())!
        return win.evaluate(
          async (window, { column, row }) => {
            // capturePage returns physical pixels on Retina, even when the
            // NativeImage reports a single 1x representation.
            const image = await window.webContents.capturePage()
            const { width } = image.getSize()
            const scale = width / window.getContentSize()[0]
            const pixels = image.toBitmap()
            const alpha = (dx: number, y: number) => {
              const x = Math.floor((column.x + dx) * scale)
              return pixels[(Math.floor(y * scale) * width + x) * 4 + 3]
            }
            const rule = alpha(4, row.y - 1)
            return {
              chrome: [
                alpha(4, (column.y + row.y) / 2),
                alpha(4, row.y + row.height / 2),
                alpha(4, row.y + row.height + 8)
              ],
              joined: rule > 178 && rule === alpha(-4, row.y - 1),
              below: [alpha(-4, row.y), alpha(1, row.y)]
            }
          },
          { column, row }
        )
      }
      await expect
        .poll(sampleJunction)
        .toEqual({ chrome: [178, 178, 178], joined: true, below: [140, 178] })
      await page.evaluate(() =>
        window.__store!.getState().updateSettings({ terminalBackgroundOpacity: 0.92 })
      )
      await expect
        .poll(sampleJunction)
        .toEqual({ chrome: [178, 178, 178], joined: true, below: [255, 178] })
      await page.evaluate(() =>
        window.__store!.getState().updateSettings({ terminalBackgroundOpacity: 0.55 })
      )
    } finally {
      await win.dispose()
    }
    await page.evaluate(() => window.__store!.getState().setRightSidebarOpen(false))
  }
  for (const [label, view] of [
    ['Triggers', 'automations'],
    ['Mobile connection', 'mobile']
  ]) {
    const button = nav.getByRole('button', { name: label, exact: true })
    await button.click()
    await expect(frame).toHaveAttribute('data-app-view', view)
    await expect(button).toHaveAttribute('aria-current', 'page')
    await expect(
      page.locator(view === 'mobile' ? '.mobile-page-root' : '[data-rail-page-header]').first()
    ).toBeVisible()
    await capture(view)
  }
  await expect(
    page.locator('.mobile-page-root').getByText(/Hide from sidebar|Show in sidebar/)
  ).toHaveCount(0)
  await nav.getByRole('button', { name: 'More', exact: true }).click()
  const customize = page.getByRole('menuitem', { name: 'Customize sidebar…' })
  await expect(customize).toBeVisible()
  await capture('more')
  await customize.click()
  await expect(page.getByRole('menuitemcheckbox', { name: 'Triggers' })).toBeVisible()
  await expect(
    page.getByRole('menuitemcheckbox', { name: /^(Tasks|Workspace board)$/ })
  ).toHaveCount(0)
  await expect(nav.getByRole('button', { name: /^(Tasks|Workspace board)$/ })).toHaveCount(0)
  const projects = page.getByRole('menuitemcheckbox', { name: 'Projects section' })
  const tree = sidebar.locator(
    '[data-sidebar-section-fold="projects"], [data-sidebar-section-fold="workspaces"]'
  )
  await expect(projects).toHaveAttribute('aria-checked', 'false')
  await expect(tree).toHaveCount(0)
  await capture('customize')
  await projects.click()
  await expect(tree).toBeVisible()
  await projects.click()
  await expect(tree).toHaveCount(0)
  await page.keyboard.press('Escape')
  await bot.click()
  await expect(frame).toHaveAttribute('data-app-view', 'terminal')
  await expect(page.locator('[data-native-chat-root]:visible').first()).toBeVisible()
  await capture('return')
  for (const [view, label] of [
    ['terminal', ''],
    ['skills', 'Skills'],
    ['plugins', 'Plugins'],
    ['artifacts', 'Artifacts'],
    ['mobile', 'Mobile connection'],
    ['automations', 'Triggers']
  ] as const) {
    if (label) {
      const button = nav.getByRole('button', { name: label, exact: true })
      await button.click()
      await expect(frame).toHaveAttribute('data-app-view', view)
      await expect(button).toHaveAttribute('aria-current', 'page')
      await expect(
        page.locator(view === 'mobile' ? '.mobile-page-root' : '[data-rail-page-header]').first()
      ).toBeVisible()
      await capture(view)
      await checkGlass(view)
    }
    await page.keyboard.press('ControlOrMeta+b')
    await expect(nav).toBeHidden()
    await expect(page.locator('[data-app-rail-item]')).toHaveCount(0)
    await expect(
      page.getByRole('button', { name: 'Toggle sidebar', exact: true }).first()
    ).toBeVisible()
    await page.keyboard.press('ControlOrMeta+b')
    await expect(nav).toBeVisible()
    await expect(frame).toHaveAttribute('data-app-view', view)
    await capture(`expanded-${view}`)
    if (label && view !== 'automations') {
      await bot.click()
      await expect(frame).toHaveAttribute('data-app-view', 'terminal')
      await expect(page.locator('[data-native-chat-root]:visible').first()).toBeVisible()
    }
  }
  const triggerHeader = page.locator('[data-rail-page-header]')
  await expect(triggerHeader.getByRole('heading', { name: 'Triggers', exact: true })).toBeVisible()
  await expect(page.locator('[data-rail-page-toolbar]')).toBeHidden()
  await triggerHeader.getByTestId('trigger-menu').click()
  await page.getByTestId('trigger-legacy').click()
  const search = page.getByRole('textbox', { name: 'Search automations' })
  await expect(search).toBeVisible()
  await page.keyboard.press('ControlOrMeta+f')
  await expect(search).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(search).not.toBeFocused()
  await page.keyboard.press('Escape')
  await expect(frame).toHaveAttribute('data-app-view', 'terminal')
  await sidebar.getByRole('button', { name: 'Settings', exact: true }).click()
  await page.getByRole('button', { name: 'Bots & Triggers', exact: true }).click()
  await expect(
    page.getByRole('switch', { name: 'Show Triggers button', exact: true })
  ).toBeAttached()
  await expect(page.getByRole('switch', { name: activity })).toHaveCount(0)
  await checkGlass('settings')
  await page.getByText('Back to app', { exact: true }).click()
  await sidebar.getByRole('button', { name: 'New topic', exact: true }).click()
  const title = page.getByPlaceholder('Topic title...')
  await title.fill('Surface check')
  await title.press('Enter')
  const topic = page.locator('[data-slot="topic-view"]:visible')
  await expect(topic).toBeVisible()
  await checkGlass('topic')
  for (const opacity of [0.25, 0.55, 1]) {
    await page.evaluate(
      async (value) =>
        window.__store!.getState().updateSettings({ terminalBackgroundOpacity: value }),
      opacity
    )
    await expect
      .poll(() =>
        topic.evaluate(() =>
          document.documentElement.style.getPropertyValue('--karas-window-surface-opacity')
        )
      )
      .toBe(String(opacity))
    await capture(`topic-${opacity}`)
  }
  expect(errors).toEqual([])
})

test.describe('opaque windows', () => {
  test.use({ initialWindowMaterial: 'off' })
  test('keeps a solid surface with a low background setting', async ({ orcaPage, electronApp }) => {
    await waitForSessionReady(orcaPage)
    await ensureTerminalVisible(orcaPage)
    await orcaPage.evaluate(() =>
      window.__store!.getState().updateSettings({
        windowMaterial: 'off',
        terminalBackgroundOpacity: 0.25,
        windowChromeOpacity: 0.7
      })
    )
    await expect(orcaPage.locator('.xterm:visible').first()).toBeVisible()
    await expect
      .poll(() => surfaceAlphas(electronApp, orcaPage))
      .toEqual({ sidebar: 255, canvas: 255 })
  })
})
