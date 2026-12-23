import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { expect, type Locator, type Page } from '@stablyai/playwright-test'
import { test as electronTest } from '../desktop/electron-fixtures/orca-app'
import {
  ensureTerminalVisible,
  waitForActiveWorktree,
  waitForSessionReady
} from '../desktop/renderer-probes/store'

const test = electronTest.extend<{ pi: { dir: string; wrapper: string } }>({
  // oxlint-disable-next-line no-empty-pattern -- Playwright fixtures require object destructuring.
  pi: async ({}, provideFixture) => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'karas-pi-openui-'))
    try {
      const script = path.join(process.cwd(), 'tests/e2e/fixtures/structured-pi-openui-stub.cjs')
      const windows = process.platform === 'win32'
      const wrapper = path.join(dir, windows ? 'pi.cmd' : 'pi')
      const cmd = `"${process.execPath}" "${script}" "${dir}"`
      const body = windows ? `@echo off\r\n${cmd} %*\r\n` : `#!/bin/sh\nexec ${cmd} "$@"\n`
      fs.writeFileSync(wrapper, body, { mode: 0o755 })
      await provideFixture({ dir, wrapper })
    } finally {
      fs.rmSync(dir, { recursive: true, force: true })
    }
  },
  orcaAppExtraEnv: async ({ pi }, provideFixture) => {
    const key = Object.keys(process.env).find((name) => name.toLowerCase() === 'path') ?? 'PATH'
    await provideFixture({
      [key]: [pi.dir, process.env[key]].filter(Boolean).join(path.delimiter),
      KARAS_BACKGROUND_LAUNCH: '1',
      KARAS_CHAT_SCRATCH_DIR: '',
      PI_CODING_AGENT_DIR: path.join(pi.dir, 'agent')
    })
  }
})

test.use({ initialWindowMaterial: 'blur' })

const ready = { timeout: 30_000 }
const desktop = { width: 1380, height: 1160 }

async function capture(page: Page, name: string) {
  const dir = process.env.KARAS_OPENUI_EVIDENCE_DIR
  if (dir) {
    await page.screenshot({ path: path.join(dir, `${name}.png`), animations: 'disabled' })
  }
}

async function openPiChat(page: Page) {
  await page.getByRole('button', { name: 'New tab', exact: true }).last().click({ force: true })
  const pi = page.getByRole('menuitem', { name: /^Pi(?:\s|$)/i }).first()
  await expect(pi).toBeVisible(ready)
  await pi.click({ force: true })
  const chat = page.locator('[data-native-chat-root="true"]:visible').last()
  await expect(chat).toBeVisible(ready)
  await expect(chat.locator('[data-karas-openui]')).toHaveCount(0, ready)
  return chat
}

async function send(chat: Locator, prompt: string) {
  await chat.getByRole('textbox').click({ force: true })
  await chat.page().keyboard.type(prompt)
  await chat.getByRole('button', { name: 'Send', exact: true }).click({ force: true })
}

type PiPrompt = { message: string; session: number; openUiSkill: boolean; scratch: boolean }

function prompts(dir: string): PiPrompt[] {
  return fs
    .readFileSync(path.join(dir, 'prompts.jsonl'), 'utf8')
    .trimEnd()
    .split('\n')
    .map((line) => JSON.parse(line))
}

async function checkReport(card: Locator) {
  await expect(card.getByText('Weekly delivery', { exact: true })).toBeVisible(ready)
  await expect(card.getByText('42', { exact: true })).toBeVisible()
  await expect(card.getByText('93%', { exact: true })).toBeVisible()
  const trend = card.locator('figure').filter({ hasText: 'Completed by day' })
  const queue = card.locator('figure').filter({ hasText: 'Open by team' })
  await expect(trend.locator('svg polyline')).toBeVisible()
  await expect(queue.locator('svg rect')).toHaveCount(3)
  await expect(queue.locator('svg rect').first()).toBeVisible()
  await expect(card.getByRole('columnheader', { name: 'Team' })).toBeVisible()
  await expect(card.getByRole('row', { name: 'Core 18 3' })).toBeVisible()
}

test('OpenUI in Pi chat renders locally and submits one report to its own conversation @golden', async ({
  orcaPage: page,
  pi
}) => {
  test.setTimeout(150_000)
  await waitForSessionReady(page)
  const external: string[] = []
  const checkNetwork = (url: string) => {
    if (/^https?:|^wss?:/.test(url) && /openui|thesys|posthog|jsdelivr|dgoeivjus9jfp/i.test(url)) {
      external.push(new URL(url).hostname)
    }
  }
  page.on('request', (request) => checkNetwork(request.url()))
  page.on('websocket', (socket) => checkNetwork(socket.url()))
  await page.setViewportSize(desktop)
  await waitForActiveWorktree(page)
  await ensureTerminalVisible(page)
  await page.evaluate(async (wrapper) => {
    await window.__store!.getState().updateSettings({
      uiLanguage: 'en',
      theme: 'light',
      nativeChatProviders: { claude: true, codex: true, pi: true },
      defaultTuiAgent: 'pi',
      agentCmdOverrides: { pi: `"${wrapper}"` },
      nativeChatInlineVisuals: false,
      nativeChatOpenUi: false
    })
  }, pi.wrapper)

  const off = await openPiChat(page)
  await send(off, 'Show the report source')
  const code = off.locator('[data-native-chat-code-content]')
  await expect(code).toContainText('send = Button("Send report")', ready)
  await expect(code).toBeVisible()
  await expect(off.locator('[data-karas-openui]')).toHaveCount(0)
  await capture(page, 'off-code')

  await page.evaluate(() => {
    const state = window.__store!.getState()
    state.openSettingsTarget({ pane: 'chat', repoId: null })
    state.openSettingsPage()
  })
  const toggle = page.locator('#chat-openui').getByRole('switch')
  const html = page.locator('#chat-inline-visuals').getByRole('switch')
  await expect(toggle).toHaveAccessibleName('OpenUI interactive cards', ready)
  await expect(toggle).not.toBeChecked()
  await toggle.click()
  await expect(toggle).toBeChecked()
  await expect(html).not.toBeChecked()
  await html.click()
  await expect(html).toBeChecked()
  await capture(page, 'settings-en')
  await page.evaluate(() => window.__store!.getState().updateSettings({ uiLanguage: 'zh' }))
  await expect(toggle).toHaveAccessibleName('OpenUI 交互卡片', ready)
  await expect(page.locator('#chat-openui')).toContainText('OpenUI 交互卡片')
  await expect(page.locator('#chat-openui')).toContainText(
    '在回复中填写表单、选择选项并提交给智能体。'
  )
  await toggle.scrollIntoViewIfNeeded()
  await capture(page, 'settings-zh')
  await page.evaluate(async () => {
    await window.__store!.getState().updateSettings({ uiLanguage: 'en' })
    window.__store!.getState().closeSettingsPage()
  })
  await checkReport(off.locator('[data-karas-openui]'))

  // A new Pi process must pick up both skills. The previous reply used a plain launch.
  const chat = await openPiChat(page)
  await send(chat, 'Show the weekly report')
  const card = chat.locator('[data-karas-openui]').first()
  const submit = card.getByRole('button', { name: 'Send report', exact: true })
  await expect(submit).toBeVisible(ready)
  await expect(submit).toBeDisabled()
  await capture(page, 'stream')
  fs.writeFileSync(path.join(pi.dir, 'finish-report'), '')
  await expect(submit).toBeEnabled(ready)
  const frame = chat.locator('iframe[title="Team capacity"]')
  await expect(frame.contentFrame().getByText('Team capacity')).toBeVisible(ready)
  for (const theme of ['light', 'dark'] as const) {
    await page.evaluate((theme) => window.__store!.getState().updateSettings({ theme }), theme)
    if (process.platform === 'darwin') {
      await expect(page.locator('html')).toHaveAttribute('data-window-material', 'blur')
    }
    await expect(frame).toHaveCSS('color-scheme', theme)
    await checkReport(card)
    await expect(submit).toBeEnabled()
    await capture(page, `coexist-${theme}`)
  }
  await page.setViewportSize({ width: 840, height: 1400 })
  await checkReport(card)
  await expect
    .poll(() => card.evaluate((el) => el.scrollWidth - el.clientWidth))
    .toBeLessThanOrEqual(1)
  await capture(page, 'glass-narrow')
  await page.setViewportSize(desktop)
  await card.locator('[data-karas-openui-view="source"]').click()
  await expect(card.getByText(/send = Button\("Send report"\)/)).toBeVisible()
  await capture(page, 'source')
  await card.locator('[data-karas-openui-view="preview"]').click()
  await expect(submit).toBeEnabled()

  const initial = prompts(pi.dir)
  expect(initial).toHaveLength(2)
  expect(initial[0]).toMatchObject({ openUiSkill: false, scratch: false })
  expect(initial[1]).toMatchObject({ openUiSkill: true, scratch: true })
  expect(initial[1]!.session).not.toBe(initial[0]!.session)
  await submit.dblclick()
  await expect(chat.getByText('Report received by Pi.', { exact: true })).toBeVisible(ready)
  await expect(card.locator('[data-karas-openui-status]')).toContainText('Submitted', ready)
  await capture(page, 'submitted')
  const received = prompts(pi.dir)
  expect(received).toHaveLength(3)
  const submission = received[2]!
  expect(submission.session).toBe(initial[1]!.session)
  expect(submission.message).toMatch(/^OpenUI \{[^\r\n]+\}$/)
  expect(JSON.parse(submission.message.slice('OpenUI '.length))).toEqual({
    type: 'openui.submit',
    messageId: expect.stringMatching(/\S/),
    blockLine: 1,
    form: null,
    label: 'Send report',
    values: {}
  })

  await send(chat, 'Show a broken card')
  const invalid = chat.locator('[data-karas-openui]').filter({ hasText: 'Unable to display card' })
  await expect(invalid).toContainText('UnknownWidget("Backlog")', ready)
  await expect(invalid).toBeVisible()
  await capture(page, 'source-error')
  expect(prompts(pi.dir).filter(({ message }) => message.startsWith('OpenUI '))).toHaveLength(1)

  await send(chat, 'Choose the next report')
  const form = chat.locator('[data-karas-openui] form').last()
  const note = form.getByRole('textbox')
  await expect(note).toBeEnabled(ready)
  await note.fill('Compare to last week')
  await note.press('Enter')
  await expect(form.getByRole('alert')).toHaveText('This field is required.')
  const weekly = form.getByRole('radio', { name: 'Weekly' })
  await weekly.click()
  await expect(weekly).toBeChecked()
  await capture(page, 'form')
  await note.press('Enter')
  await expect(form.locator('[data-karas-openui-status]')).toHaveText('Submitted', ready)
  await expect(chat.getByText('Selection received by Pi.', { exact: true })).toBeVisible(ready)
  await capture(page, 'form-submitted')
  const responses = prompts(pi.dir).filter(({ message }) => message.startsWith('OpenUI '))
  expect(responses).toHaveLength(2)
  expect(responses[1]!.session).toBe(submission.session)
  expect(JSON.parse(responses[1]!.message.slice('OpenUI '.length))).toMatchObject({
    form: 'report',
    label: 'Send selection',
    values: { period: 'Weekly', note: 'Compare to last week' }
  })
  await expect(page.locator('[data-openui-devtools-auto-mount]')).toHaveCount(0)
  expect(external).toEqual([])
})
