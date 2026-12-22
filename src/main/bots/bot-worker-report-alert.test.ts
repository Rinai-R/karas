import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, expect, it, vi } from 'vitest'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { WorkerReportReceipt } from '../runtime/orchestration/db/worker-reports/worker-report-store'
import { inProcessWorker } from '../worker-threads/in-process-worker.test-fixture'
import { makeTestBot } from './bot.test-fixture'
import { ensureWorkerReportAlert, reconcileWorkerReportAlerts } from './bot-worker-report-alert'
import { BotsDbWorkerClient } from './db-worker/bots-db-worker-client'
import { closeBotsDbStores, handleBotsDbRequest } from './db-worker/bots-db-worker-entry'

const bot = makeTestBot({ paused: true })
const actor = { kind: 'bot', botId: bot.id, chatId: 'chat' } as const
const owner = { kind: 'owner' } as const
const privateList = {
  botId: bot.id,
  statuses: ['needs_you'],
  limit: 100,
  includeOwnerAlerts: true
} as const
const cleanup: (() => void)[] = []
afterEach(() => cleanup.splice(0).forEach((dispose) => dispose()))

function receipt(kind: WorkerReportReceipt['kind'], eventId: string = kind): WorkerReportReceipt {
  return {
    kind,
    eventId,
    dispatchId: 'private-dispatch',
    attemptId: 'private-dispatch',
    runId: 'private-run',
    taskId: 'private-task',
    originRef: null,
    reason: 'private-reason',
    episode: 1,
    sourceRef: 'private-source',
    messageId: null,
    observedAt: 1,
    lastEvidenceAt: null,
    stopRequestedAt: null,
    dueAt: 2,
    receivedAt: null,
    handledAt: null,
    dispositionRef: null,
    escalatedAt: null,
    version: 1
  }
}

function setup(shared = false) {
  const dir = mkdtempSync(join(tmpdir(), 'worker-report-alert-'))
  const client = new BotsDbWorkerClient(inProcessWorker(handleBotsDbRequest).factory)
  cleanup.push(() => {
    client.dispose()
    closeBotsDbStores()
    rmSync(dir, { recursive: true, force: true })
  })
  const store = client.items(join(dir, 'bot-items.sqlite'))
  const changed = vi.fn()
  const runtime = {
    bots: { list: () => [shared ? { ...bot, shares: [{ kind: 'account' }] } : bot] },
    botItems: {
      store: () => store,
      existingStore: async () => store,
      changed,
      numbers: { saw: vi.fn() }
    }
  }
  const add = async (accounts?: string[]) => {
    const { uid } = await store.add(
      {
        ownerBotId: bot.id,
        chatId: actor.chatId,
        source: { kind: 'chat', title: null },
        title: 'Release',
        status: 'working',
        actsForAccounts: accounts,
        links: [{ kind: 'dispatch', ref: 'private-dispatch' }]
      },
      actor
    )
    return uid
  }
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the host uses only this bot list and the real async Items worker.
  return { runtime: runtime as unknown as OrcaRuntimeService, store, add, changed }
}

it('replays a committed escalation across restart, then restores the exact previous wait without mail', async () => {
  const { runtime, store, add } = setup()
  const uid = await add()
  await store.set(uid, { status: 'waiting', note: 'Review pending' }, actor)
  const before = await store.get(uid)
  const report = receipt('unknown')
  expect(await ensureWorkerReportAlert(runtime, bot.id, report, uid)).toBe(true)
  const shown = await store.showRows(uid, 0, 20)
  expect(shown.rows.items[0]).toMatchObject({ status: 'needs_you', title: 'Release' })
  expect(shown.rows.questions[uid]?.data.text).toMatch(/^Worker status is unknown\./)
  const event = shown.events.at(-1)!
  expect(event).toMatchObject({ kind: 'status', actor: { kind: 'karas', why: 'worker-report' } })
  closeBotsDbStores()
  expect(await ensureWorkerReportAlert(runtime, bot.id, report, uid)).toBe(true)
  expect(await store.showRows(uid, 0, 20)).toEqual(shown)
  expect(await store.workerReportAlert(report.eventId)).toEqual({
    uid,
    botId: bot.id,
    statusEventId: event.id,
    version: shown.rows.items[0]!.version,
    retired: false
  })
  await reconcileWorkerReportAlerts(runtime, async (ids) => new Set(ids))
  expect((await store.get(uid))?.status).toBe('needs_you')
  await reconcileWorkerReportAlerts(runtime, async () => new Set())
  expect(await store.get(uid)).toMatchObject({ status: 'waiting', waitEvent: before!.waitEvent })
  expect((await store.viewRows([uid])).waits[uid]?.data.note).toBe('Review pending')
  expect(await ensureWorkerReportAlert(runtime, bot.id, report, uid)).toBe(false)
  expect((await store.owedMail(0)).mails).toEqual([])
})

it.each([
  ['failed', 'Worker failed'],
  ['blocked', 'Worker is blocked'],
  ['unknown', 'Worker status is unknown']
] as const)(
  'keeps a %s alert private on a shared bot, with no receipt or chat details',
  async (kind, title) => {
    const { runtime, store, add } = setup(true)
    const uid = await add()
    const before = await store.showRows(uid, 0, 20)
    const report = receipt(kind, 'private-event')
    await Promise.all([
      ensureWorkerReportAlert(runtime, bot.id, report, uid),
      ensureWorkerReportAlert(runtime, bot.id, report, null)
    ])
    expect(await store.showRows(uid, 0, 20)).toEqual(before)
    const { items, counts } = await store.list(privateList)
    expect(counts).toEqual({ working: 1, needs_you: 1 })
    const alert = items[0]!
    expect(alert).toMatchObject({ title, assigneeKind: 'owner', actsForAccounts: null })
    const shown = await store.showRows(alert.uid, 0, 20)
    expect(shown.rows.questions[alert.uid]?.data.text).toContain(`${title}.`)
    expect(JSON.stringify(shown)).not.toContain('private-')
    expect((await store.needsYou([bot.id], report.dueAt)).counts).toEqual({ [bot.id]: 1 })
    expect((await store.list({ ...privateList, includeOwnerAlerts: false })).counts).toEqual({
      working: 1
    })
    expect(await store.get(alert.uid)).toBeNull()
    expect(await store.byNumber(alert.number)).toBeNull()
    const teammate = { ...owner, person: { accountId: 'team', name: 'Team' } }
    await expect(
      store.ownerStatus({ uids: [alert.uid], to: 'done' }, teammate)
    ).rejects.toMatchObject({ code: 'not_found' })
    await expect(store.ownerComment(alert.uid, 'Reply', teammate)).rejects.toMatchObject({
      code: 'not_found'
    })
    await reconcileWorkerReportAlerts(runtime, async () => new Set())
    expect((await store.get(alert.uid, true))?.status).toBe('done')
    expect((await store.owedMail(0)).mails).toEqual([])
  }
)

it('preserves an intervening owner question and any later manual disposition', async () => {
  const { store, runtime, add } = setup()
  const uid = await add()
  const linked = { uid, expectedVersion: (await store.get(uid))!.version }
  await store.set(uid, { status: 'needs_you', comment: 'Publish?' }, actor)
  const prior = await store.showRows(uid, 0, 20)
  const input = {
    linked,
    eventId: 'stale',
    botId: bot.id,
    title: 'Worker failed',
    question: 'Review?'
  }
  const alert = (await store.putWorkerReportAlert(input))!
  expect(alert.uid).not.toBe(uid)
  expect(await store.showRows(uid, 0, 20)).toEqual(prior)
  await store.ownerStatus({ uids: [alert.uid], to: 'waiting', note: 'On hold' }, owner)
  const held = await store.showRows(alert.uid, 0, 20)
  await reconcileWorkerReportAlerts(runtime, async () => new Set())
  expect(await store.showRows(alert.uid, 0, 20)).toEqual(held)
  expect((await store.workerReportAlert('stale'))?.retired).toBe(true)
  expect((await store.owedMail(0)).mails).toEqual([])
})

it('does not overwrite a teammate Item or a newer manual edit after a report is cancelled', async () => {
  const { store, runtime, add } = setup()
  const shared = await add(['team'])
  const mine = await add()
  await ensureWorkerReportAlert(runtime, bot.id, receipt('blocked'), shared)
  await ensureWorkerReportAlert(runtime, bot.id, receipt('failed'), mine)
  expect((await store.get(shared))?.status).toBe('working')
  expect((await store.workerReportAlert('failed'))?.uid).toBe(mine)
  await store.set(mine, { status: 'needs_you', comment: 'Ship now?' }, actor)
  const manual = await store.showRows(mine, 0, 20)
  await expect(
    reconcileWorkerReportAlerts(runtime, async () => {
      throw new Error('offline')
    })
  ).rejects.toThrow('offline')
  expect(await store.openWorkerReportAlerts('', 10)).toEqual(['blocked', 'failed'])
  await reconcileWorkerReportAlerts(runtime, async () => new Set())
  expect(await store.showRows(mine, 0, 20)).toEqual(manual)
  expect(await store.openWorkerReportAlerts('', 10)).toEqual([])
})

it('reaches later withdrawals while an earlier page stays active and never alerts for success or cancellation', async () => {
  const { store, runtime } = setup()
  for (const kind of ['cancelled', 'succeeded'] as const) {
    expect(await ensureWorkerReportAlert(runtime, bot.id, receipt(kind), null)).toBe(false)
  }
  for (let n = 0; n < 65; n++) {
    await ensureWorkerReportAlert(
      runtime,
      bot.id,
      receipt('blocked', String(n).padStart(2, '0')),
      null
    )
  }
  const active = async (ids: string[]) => new Set(ids.filter((id) => id !== '64'))
  await reconcileWorkerReportAlerts(runtime, active)
  expect((await store.workerReportAlert('64'))?.retired).toBe(false)
  await reconcileWorkerReportAlerts(runtime, active)
  expect((await store.workerReportAlert('64'))?.retired).toBe(true)
  expect((await store.list(privateList)).counts).toEqual({ needs_you: 64, done: 1 })
})
