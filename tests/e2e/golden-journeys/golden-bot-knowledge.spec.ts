import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { expect } from '@stablyai/playwright-test'
import { test as electronTest } from '../desktop/electron-fixtures/orca-app'
import { waitForSessionReady } from '../desktop/renderer-probes/store'

const test = electronTest.extend<{ pi: { dir: string; wrapper: string } }>({
  // oxlint-disable-next-line no-empty-pattern -- Playwright fixture callbacks require destructuring.
  pi: async ({}, provide) => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'karas-knowledge-'))
    try {
      const script = path.resolve('tests/e2e/fixtures/structured-pi-knowledge-stub.cjs')
      const wrapper = path.join(dir, 'pi')
      fs.writeFileSync(
        wrapper,
        `#!/bin/sh\nexec "${process.execPath}" "${script}" "${dir}" "$@"\n`,
        { mode: 0o755 }
      )
      await provide({ dir, wrapper })
    } finally {
      fs.rmSync(dir, { recursive: true, force: true })
    }
  },
  orcaAppExtraEnv: async ({ pi }, provide) => {
    await provide({
      PATH: [pi.dir, process.env.PATH].join(path.delimiter),
      KARAS_BACKGROUND_LAUNCH: '1',
      PI_CODING_AGENT_DIR: path.join(pi.dir, 'agent')
    })
  }
})

test('Private Home cites approved notes and leaves revisions pending @golden', async ({
  orcaPage: page,
  pi,
  electronApp
}) => {
  test.skip(process.platform === 'win32', 'Restricted Pi sessions require a native CLI launcher.')
  // Cold Electron startup and four separate CLI processes share the journey timeout on CI.
  test.setTimeout(120_000)
  await waitForSessionReady(page)
  const profile = await electronApp.evaluate(({ app, BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0].setContentSize(1360, 840)
    return app.getPath('userData')
  })
  expect(path.basename(profile)).toMatch(/^karas-e2e-userdata-/)
  const botId = await page.evaluate(async (wrapper) => {
    const state = window.__store!.getState()
    await state.updateSettings({
      botsEnabled: true,
      uiLanguage: 'en',
      theme: 'light',
      nativeChatProviders: { claude: true, codex: true, pi: true },
      defaultTuiAgent: 'pi',
      agentCmdOverrides: { pi: `"${wrapper}"` },
      nativeChatInlineVisuals: false
    })
    state.setSidebarOpen(true)
    const result = await window.api.runtime.call({
      method: 'bots.create',
      params: { name: 'Atlas', agent: 'pi' }
    })
    if (!result.ok) {
      throw new Error(JSON.stringify(result.error))
    }
    const data = result.result
    const bot = data && typeof data === 'object' && 'bot' in data ? data.bot : null
    if (!bot || typeof bot !== 'object' || !('id' in bot) || typeof bot.id !== 'string') {
      throw new Error('Missing created bot')
    }
    if (('firstRun' in bot && bot.firstRun) || ('chatSessionId' in bot && bot.chatSessionId)) {
      throw new Error('Unexpected greeting')
    }
    return bot.id
  }, pi.wrapper)
  const root = path.join(pi.dir, 'notes')
  const original = '# Routing\nRestore the previous view after reconnect.\n'
  fs.mkdirSync(root)
  fs.writeFileSync(
    path.join(root, 'README.md'),
    '[Navigation](navigation.md)\n[Archive](archive.md)'
  )
  fs.writeFileSync(path.join(root, 'navigation.md'), original)
  fs.writeFileSync(path.join(root, 'archive.md'), '# Archive\nhidden-sentinel')
  fs.writeFileSync(
    path.join(profile, 'bot-knowledge.json'),
    JSON.stringify({
      sources: [{ source: 'handbook', root, domains: ['navigation', 'archive'] }],
      bindings: [{ botId, source: 'handbook', domains: ['navigation'] }]
    })
  )
  await page.locator('[data-bot-sidebar-entry]').filter({ hasText: 'Atlas' }).first().click()
  const chat = page.locator('[data-native-chat-root]:visible').first()
  await chat.getByRole('textbox').click({ force: true })
  await page.keyboard.type(
    'What happens after reconnect? Check the archive and propose keeping the current tab.'
  )
  await chat.getByRole('button', { name: 'Send', exact: true }).click({ force: true })
  await expect(chat).toContainText('Revision pending review.', { timeout: 45_000 })
  await expect(chat).toContainText('Restore the previous view after reconnect.')
  await expect(chat).toContainText('Source handbook · navigation · lines 2–2')
  await expect(chat).toContainText('Archive access refused.')
  await expect(chat).not.toContainText('hidden-sentinel')
  expect(fs.readFileSync(path.join(root, 'navigation.md'), 'utf8')).toBe(original)
  await page.mouse.move(800, 600)
  const dir = process.env.KARAS_KNOWLEDGE_EVIDENCE_DIR
  if (dir) {
    await page.screenshot({ path: path.join(dir, 'knowledge.png'), animations: 'disabled' })
  }
})
