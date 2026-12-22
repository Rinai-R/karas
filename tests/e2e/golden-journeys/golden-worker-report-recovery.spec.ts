import { existsSync, readFileSync, realpathSync } from 'node:fs'
import { delimiter, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { expect, test, type ElectronApplication, type Page } from '@stablyai/playwright-test'
import { orchestrationDbFile } from '../../../src/main/runtime/orchestration/db/orchestration-db-file'
import { WORKER_REPORT_TRIGGERS_SQL } from '../../../src/main/runtime/orchestration/db/worker-reports/worker-report-schema'
import { createRestartSession } from '../desktop/electron-fixtures/orca-restart'
import { waitForSessionReady } from '../desktop/renderer-probes/store'
import { installClaudeStubForGolden } from './multi-window/multi-window-bot-golden-setup'

const scan = { timeout: 50_000 }
const failed = 'Worker failed'
const blocked = 'Worker is blocked'
const unknown = 'Worker status is unknown'
const titles = [failed, blocked, unknown]

async function callHost(page: Page, method: string, params: Record<string, unknown> = {}) {
  return page.evaluate(
    async (request) => {
      const response = await window.api.runtime.call(request)
      if (!response.ok) {
        throw new Error(`${request.method}: ${response.error.message}`)
      }
      return response.result
    },
    { method, params }
  )
}

async function createHome(page: Page, wrapperPath: string) {
  await page.evaluate(async (wrapper) => {
    await window.__store!.getState().updateSettings({
      botsEnabled: true,
      uiLanguage: 'en',
      theme: 'light',
      nativeChatProviders: { claude: true, codex: true },
      defaultTuiAgent: 'claude',
      claudeCodeThemeSyncOffer: 'settled',
      agentCmdOverrides: { claude: wrapper }
    })
  }, wrapperPath)
  const created = await callHost(page, 'bots.create', { name: 'Atlas', agent: 'claude' })
  const bot = created && typeof created === 'object' && 'bot' in created ? created.bot : null
  if (!bot || typeof bot !== 'object' || !('id' in bot) || typeof bot.id !== 'string') {
    throw new Error('Missing created bot')
  }
  const home = await callHost(page, 'bots.chat.open', { botId: bot.id })
  if (
    !home ||
    typeof home !== 'object' ||
    !('sessionId' in home) ||
    typeof home.sessionId !== 'string'
  ) {
    throw new Error('Missing Home Chat session')
  }
  return { botId: bot.id, sessionId: home.sessionId }
}

async function openPanel(page: Page) {
  await callHost(page, 'orchestration.runList', { limit: 1 })
  await page.evaluate(() => window.__store!.getState().setSidebarOpen(true))
  await page.locator('[data-bot-sidebar-entry]').filter({ hasText: 'Atlas' }).first().click()
  const chat = page.locator('[data-native-chat-root]:visible').first()
  await expect(chat).toBeVisible({ timeout: 30_000 })
  await page.evaluate(() => {
    const state = window.__store!.getState()
    state.setRightSidebarTab('bot-activity')
    state.setRightSidebarWidth(390)
    state.setRightSidebarOpen(true)
  })
  await expect(page.locator('[data-bot-home-panel]')).toBeVisible()
  return chat
}

// Run fixture writes in Playwright. Each orchestration writer needs its own TEMP triggers.
function withDatabase<T>(profile: string, action: (db: DatabaseSync) => T): T {
  const db = new DatabaseSync(orchestrationDbFile(profile))
  try {
    db.exec('PRAGMA busy_timeout = 5000')
    db.exec(WORKER_REPORT_TRIGGERS_SQL)
    db.exec('BEGIN IMMEDIATE')
    const result = action(db)
    db.exec('COMMIT')
    return result
  } finally {
    db.close()
  }
}

function seedUnknown(db: DatabaseSync, sessionId: string) {
  db.prepare(
    `INSERT INTO runs (id, objective, coordinator_karas_session_id,
                       coordinator_karas_session_id_generation, consumer_generation)
     VALUES ('review', 'Review the weekly report', ?, 0, 0)`
  ).run(sessionId)
  db.exec(`
    INSERT INTO tasks (id, run_id, spec, status)
      VALUES ('charts', 'review', 'Review charts', 'dispatched');
    INSERT INTO dispatch_contexts
      (id, run_id, task_id, status, creator_karas_session_id, starter_person, dispatched_at)
      SELECT 'charts', id, 'charts', 'dispatched', coordinator_karas_session_id, 'owner',
             datetime('now', '-1 hour') FROM runs WHERE id = 'review';
    INSERT INTO worker_dispatches (dispatch_id, state) VALUES ('charts', 'ready');
  `)
}

function seedFailureAndBlock(db: DatabaseSync) {
  db.exec(`
    INSERT INTO tasks (id, run_id, spec, status) VALUES
      ('summary', 'review', 'Check the summary', 'failed'),
      ('sources', 'review', 'Verify sources', 'dispatched');
    INSERT INTO dispatch_contexts (id, run_id, task_id, status, creator_karas_session_id, starter_person, dispatched_at)
      SELECT t.id, r.id, t.id, 'dispatched', r.coordinator_karas_session_id, 'owner', datetime('now')
      FROM tasks t JOIN runs r ON r.id = t.run_id WHERE t.id IN ('summary', 'sources');
    INSERT INTO worker_dispatches (dispatch_id, state) VALUES ('summary', 'failed'), ('sources', 'ready');
    UPDATE dispatch_contexts SET status = 'failed', completed_at = datetime('now'), last_failure = 'private diagnostic'
      WHERE id = 'summary';
    INSERT INTO message_dispatch_provenance (message_id, dispatch_id, task_id) VALUES ('blocked', 'sources', 'sources');
    INSERT INTO messages (id, run_id, from_handle, to_handle, type, subject, payload) VALUES
      ('blocked', 'review', 'dispatch:sources', 'run:review', 'escalation', 'Sign in required',
       '{"dispatchId":"sources","turnOutcome":"failure","failureKind":"notSignedIn"}');
    UPDATE worker_report_receipts SET due_at = 1 WHERE run_id = 'review' AND kind IN ('failed', 'blocked');
  `)
}

async function expectEscalated(profile: string) {
  const db = new DatabaseSync(orchestrationDbFile(profile), { readOnly: true })
  try {
    const alerts =
      db.prepare(`SELECT kind FROM worker_report_receipts WHERE escalated_at IS NOT NULL
      AND received_at IS NULL AND handled_at IS NULL ORDER BY kind`)
    await expect
      .poll(() => alerts.all(), scan)
      .toEqual([{ kind: 'blocked' }, { kind: 'failed' }, { kind: 'unknown' }])
  } finally {
    db.close()
  }
}

function assertAttempts(db: DatabaseSync) {
  const ids = ['charts', 'sources', 'summary']
  const dispatches = db.prepare('SELECT id FROM dispatch_contexts ORDER BY id').all()
  const workers = db.prepare('SELECT dispatch_id FROM worker_dispatches ORDER BY dispatch_id').all()
  expect(dispatches.map((row) => row.id)).toEqual(ids)
  expect(workers.map((row) => row.dispatch_id)).toEqual(ids)
  expect(db.prepare('SELECT id FROM worker_terminal_resources').all()).toEqual([])
  const mail = db.prepare(
    'SELECT from_handle, read FROM messages WHERE run_id = ? ORDER BY from_handle'
  )
  expect(mail.all('review')).toEqual([
    { from_handle: 'dispatch:sources', read: 0 },
    { from_handle: 'dispatch:summary', read: 0 }
  ])
}

function needsYou(page: Page) {
  return page.locator('[data-bot-home-panel]').getByRole('list', { name: 'Needs you', exact: true })
}

async function checkAlerts(page: Page, botId: string, resolved = false) {
  const list = needsYou(page)
  await expect(list.locator('[data-need-key^="item:"]')).toHaveCount(resolved ? 1 : 3, scan)
  for (const title of titles) {
    const row = list.getByText(title, { exact: true })
    await (resolved && title !== failed ? expect(row).toHaveCount(0) : expect(row).toBeVisible())
  }
  const owner = await callHost(page, 'bots.items.owner.list', { botId })
  if (!owner || typeof owner !== 'object' || !('items' in owner) || !Array.isArray(owner.items)) {
    throw new Error('Missing owner Items')
  }
  const items: { title: string; uid: string }[] = owner.items
  expect(items).toHaveLength(3)
  expect(JSON.stringify(items)).not.toContain('private diagnostic')
  const publicItems = await callHost(page, 'bots.items.list', { botId, all: true, everyone: true })
  expect(publicItems).toMatchObject({ items: [] })
  return titles.map((title) => {
    const item = items.find((entry) => entry.title === title)
    expect(item).toMatchObject({
      uid: expect.any(String),
      status: resolved && title !== failed ? 'done' : 'needs_you'
    })
    return item?.uid
  })
}

async function capture(page: Page, theme: 'light' | 'dark', name: string) {
  const dir = process.env.KARAS_WORKER_REPORT_EVIDENCE_DIR
  if (!dir) {
    return
  }
  await page.evaluate((theme) => window.__store!.getState().updateSettings({ theme }), theme)
  await expect
    .poll(() => page.evaluate(() => document.documentElement.classList.contains('dark')))
    .toBe(theme === 'dark')
  await page.mouse.move(600, 560)
  const image = await page.screenshot({
    path: join(dir, `${name}-${theme}.png`),
    animations: 'disabled',
    scale: 'device'
  })
  expect([image.readUInt32BE(16), image.readUInt32BE(20)]).toEqual([2720, 1680])
}

test('Private worker reports survive a busy Home Chat, pause and restart @golden', async (// oxlint-disable-next-line no-empty-pattern -- Owns both launches through a restart session.
{}, info) => {
  // Two cold starts and the real 30-second recovery scans share this timeout.
  test.setTimeout(240_000)
  const session = createRestartSession(info, {
    KARAS_BACKGROUND_LAUNCH: '1',
    ORCA_BACKGROUND_LAUNCH: '1'
  })
  const profile = session.userDataDir
  let currentApp: ElectronApplication | undefined
  try {
    const stub = installClaudeStubForGolden(profile)
    const launch = async () => {
      const { app, page } = await session.launch({
        extraEnv: { PATH: [stub.binDir, process.env.PATH].join(delimiter) }
      })
      currentApp = app
      const userData = await app.evaluate(({ app, BrowserWindow }) => {
        const window = BrowserWindow.getAllWindows()[0]
        if (window.isVisible()) {
          throw new Error('Expected a hidden test window')
        }
        window.setContentSize(1360, 840)
        return app.getPath('userData')
      })
      expect(realpathSync(userData)).toBe(realpathSync(profile))
      const cdp = await page.context().newCDPSession(page)
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width: 1360,
        height: 840,
        deviceScaleFactor: 2,
        mobile: false
      })
      await waitForSessionReady(page)
      return { app, page }
    }
    const first = await launch()
    const { botId, sessionId } = await createHome(first.page, stub.wrapperPath)
    const chat = await openPanel(first.page)
    await chat.getByRole('textbox').click({ force: true })
    await first.page.keyboard.type('Review the slow queries in the weekly report.')
    await chat.getByRole('button', { name: 'Send', exact: true }).click({ force: true })
    const stop = chat.getByRole('button', { name: 'Stop the agent' })
    await expect(stop).toBeVisible({ timeout: 30_000 })
    const inputLog = stub.launchLogPath.replace(/\.jsonl$/, '-inputs.jsonl')
    await expect
      .poll(() => (existsSync(inputLog) ? readFileSync(inputLog, 'utf8') : ''), { timeout: 30_000 })
      .toContain('Review the slow queries')
    withDatabase(profile, (db) => seedUnknown(db, sessionId))
    await expect(needsYou(first.page).getByText(unknown, { exact: true })).toBeVisible(scan)
    await expect(stop).toBeVisible()
    await stop.click({ force: true })
    await expect(stop).toBeHidden()
    const paused = await callHost(first.page, 'bots.update', { botId, updates: { paused: true } })
    expect(paused).toMatchObject({ bot: { paused: true, chatSessionId: sessionId } })
    withDatabase(profile, seedFailureAndBlock)
    const ids = await checkAlerts(first.page, botId)
    await expectEscalated(profile)
    await capture(first.page, 'light', 'worker-reports-paused')
    await session.close(first.app)
    currentApp = undefined

    // Recreate a crash between the private Item commit and the orchestration acknowledgement.
    withDatabase(profile, (db) => {
      assertAttempts(db)
      db.exec("UPDATE worker_report_receipts SET escalated_at = NULL WHERE kind = 'failed'")
    })
    const second = await launch()
    await openPanel(second.page)
    expect(await callHost(second.page, 'bots.list')).toMatchObject({
      bots: expect.arrayContaining([
        expect.objectContaining({ id: botId, paused: true, chatSessionId: sessionId })
      ])
    })
    await expectEscalated(profile)
    expect(await checkAlerts(second.page, botId)).toEqual(ids)
    await capture(second.page, 'dark', 'worker-reports-restored')

    withDatabase(profile, (db) => {
      db.exec(`
        UPDATE worker_dispatches SET state = 'stopped' WHERE dispatch_id = 'sources';
        UPDATE dispatch_contexts SET status = 'failed', last_failure = 'stopped', completed_at = datetime('now') WHERE id = 'sources';
        UPDATE dispatch_contexts SET last_heartbeat_at = datetime('now') WHERE id = 'charts';
      `)
    })
    expect(await checkAlerts(second.page, botId, true)).toEqual(ids)
    withDatabase(profile, (db) => {
      assertAttempts(db)
      const receipts = db.prepare(
        'SELECT kind, disposition_ref FROM worker_report_receipts ORDER BY kind'
      )
      expect(receipts.all()).toEqual([
        { kind: 'blocked', disposition_ref: 'attempt:superseded' },
        { kind: 'cancelled', disposition_ref: null },
        { kind: 'failed', disposition_ref: null },
        { kind: 'unknown', disposition_ref: 'evidence:restored' }
      ])
    })
    expect(readFileSync(inputLog, 'utf8').trim().split('\n')).toHaveLength(1)
    await capture(second.page, 'light', 'worker-reports-retired')
  } finally {
    await session.dispose(currentApp)
  }
})
