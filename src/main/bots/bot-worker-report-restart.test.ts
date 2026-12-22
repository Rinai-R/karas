import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it } from 'vitest'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { OrchestrationDb } from '../runtime/orchestration/db/orchestration-db'
import { workerReportClient } from '../runtime/orchestration/worker-reports/report-client'
import { makeTestBot } from './bot.test-fixture'
import { inProcessBotsDbWorkerClient } from './bot-work-worker.test-fixture'
import { reconcileBotReports } from './bot-worker-reports'
import { closeBotsDbStores } from './db-worker/bots-db-worker-entry'

const bot = makeTestBot({ paused: true })
const sessionId = 'original-chat'
const scope = { runId: 'run', creatorSessionId: sessionId }
let dir: string
let db: OrchestrationDb
let client: ReturnType<typeof inProcessBotsDbWorkerClient>
const items = () => client.items(join(dir, 'items.sqlite'))
const reports = () => workerReportClient(client)
function open() {
  db = new OrchestrationDb(join(dir, 'reports.sqlite'))
  client = inProcessBotsDbWorkerClient()
}
function close() {
  client.dispose()
  closeBotsDbStores()
  db.close()
}
beforeEach(async () => {
  dir = mkdtempSync(join(tmpdir(), 'report-restart-'))
  open()
  db.db.exec(`
    INSERT INTO runs(id,objective,coordinator_karas_session_id,coordinator_karas_session_id_generation) VALUES ('run','test','original-chat',0);
    INSERT INTO tasks(id,run_id,spec,status) VALUES ('task','run','test','dispatched');
    INSERT INTO dispatch_contexts(id,run_id,task_id,status,creator_karas_session_id) VALUES ('first','run','task','dispatched','original-chat');
    INSERT INTO worker_dispatches(dispatch_id,state) VALUES ('first','ready');`)
  await reports()(db, { kind: 'bindBot', dispatchId: 'first', sessionId, botId: bot.id })
})
afterEach(() => {
  close()
  rmSync(dir, { recursive: true, force: true })
})

async function sweep(restart = false, interrupt?: { beforeWrite?: () => Promise<void> }) {
  if (restart) {
    close()
    open()
  }
  let active = true
  const store = items()
  const put = store.putWorkerReportAlert
  const runtime = {
    bots: { list: () => [bot] },
    getOrchestrationDb: () => db,
    workerReports: reports(),
    botItems: {
      store: () =>
        interrupt
          ? {
              ...store,
              async putWorkerReportAlert(input: Parameters<typeof put>[0]) {
                await interrupt.beforeWrite?.()
                return put(input)
              }
            }
          : store,
      existingStore: async () => items(),
      numbers: { saw() {} },
      changed() {
        if (interrupt) {
          active = false
        }
      }
    }
  }
  for (let i = 0; i < 2; i++) {
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the paused host uses real orchestration and Items workers without a window.
    await reconcileBotReports(runtime as unknown as OrcaRuntimeService, db, () => active)
    if (!active) {
      break
    }
  }
  expect(db.db.prepare('SELECT id FROM dispatch_contexts').all()).toEqual([{ id: 'first' }])
  return (
    await items().list({
      botId: bot.id,
      statuses: ['needs_you'],
      limit: 20,
      includeOwnerAlerts: true
    })
  ).items
}
async function overdue(failed = false) {
  if (failed) {
    db.db.exec('UPDATE dispatch_contexts SET failure_count=2')
    db.failDispatch('first', 'agent_prompt_stalled', { workerProcessExited: true })
  } else {
    db.insertMessage({
      id: 'mail',
      runId: 'run',
      from: 'dispatch:first',
      to: 'run:run',
      senderDispatchId: 'first',
      subject: 'Blocked',
      type: 'escalation',
      payload: JSON.stringify({
        dispatchId: 'first',
        turnOutcome: 'failure',
        failureKind: 'notSignedIn'
      })
    })
  }
  db.db.exec('UPDATE worker_report_receipts SET due_at=1')
  const alerts = await sweep()
  expect(alerts).toHaveLength(1)
  return alerts[0].uid
}
async function missedHandlingWindow() {
  const uid = await overdue()
  db.db.exec(`UPDATE messages SET read=1,whole_offer_operation_id='op' WHERE id='mail';
    UPDATE worker_report_receipts SET observed_at=observed_at-920000`)
  const { eventId, version, observedAt } = (await reports()(db, { kind: 'pending', scope }))
    .items[0]
  await reports()(db, {
    kind: 'receive',
    eventId,
    version,
    scope,
    sessionId,
    operationId: 'op',
    acceptedAt: observedAt + 10000
  })
  return { uid, eventId }
}

it.each(['before write', 'after crash', 'no action'])(
  'recovers a handling commit interrupted before acknowledgement: %s',
  async (mode) => {
    const { uid, eventId } = await missedHandlingWindow()
    const done = async () => {
      await items().ownerStatus({ uids: [uid], to: 'done' }, { kind: 'owner' })
    }
    if (mode === 'after crash') {
      // Simulate a prior host that committed both deliveries before withdrawing the first.
      await items().putWorkerReportAlert({
        eventId: `handling:${eventId}`,
        botId: bot.id,
        linked: null,
        title: 'Blocked',
        question: 'Review?'
      })
      close()
      open()
      await done()
    } else {
      const visible = await sweep(false, {
        beforeWrite: mode === 'before write' ? done : undefined
      })
      expect(await items().workerReportAlert(`handling:${eventId}`)).not.toBeNull()
      if (mode === 'no action') {
        expect(visible).toHaveLength(1)
      }
    }
    for (let i = 0; i < 2; i++) {
      const visible = await sweep(true)
      const pending = (await reports()(db, { kind: 'pending', scope })).items
      if (mode === 'no action') {
        expect(visible).toHaveLength(1)
        expect(visible[0].uid).toBe((await items().workerReportAlert(`handling:${eventId}`))?.uid)
        expect(pending).toMatchObject([
          { eventId, handledAt: null, escalatedAt: expect.any(Number) }
        ])
      } else {
        expect(visible).toEqual([])
        expect(pending).toEqual([])
        expect(
          db.db.prepare('SELECT disposition_ref FROM worker_report_receipts').get()?.disposition_ref
        ).toContain(`item:${uid}:`)
      }
    }
  }
)
it.each(['cancel', 'correct'])(
  'retires the commented question on restart after %s',
  async (mode) => {
    const uid = await overdue(mode === 'correct')
    await items().ownerComment(
      uid,
      'Keep this note',
      { kind: 'owner' },
      [],
      undefined,
      undefined,
      undefined,
      true
    )
    if (mode === 'cancel') {
      db.beginWorkerStop('first', 'runtime')
      db.settleWorkerStop('first')
    } else {
      expect(
        db.settleWorkerReport({
          taskId: 'task',
          dispatchId: 'first',
          outcome: 'succeeded',
          result: 'done'
        })
      ).toMatchObject({ action: 'settled' })
    }
    expect(await sweep(true)).toEqual([])
    expect((await items().get(uid, true))?.status).toBe('done')
    expect(await items().events(uid, 0, 20)).toContainEqual(
      expect.objectContaining({ data: expect.objectContaining({ text: 'Keep this note' }) })
    )
  }
)
it('keeps a disposition committed during the handoff from escalating again', async () => {
  const uid = await overdue()
  const { eventId, version } = (await reports()(db, { kind: 'pending', scope })).items[0]
  db.db.exec("UPDATE messages SET read=1,whole_offer_operation_id='op' WHERE id='mail'")
  await reports()(db, { kind: 'receive', eventId, version, scope, sessionId, operationId: 'op' })
  await items().ownerStatus({ uids: [uid], to: 'done' }, { kind: 'owner' })
  expect(await sweep(true)).toEqual([])
  expect((await reports()(db, { kind: 'pending', scope })).items).toEqual([])
  db.db.exec('UPDATE worker_report_receipts SET due_at=1')
  expect(await sweep(true)).toEqual([])
})
it('withdraws a late receive alert across restart and escalates handling once despite duplicate receipt', async () => {
  const uid = await overdue()
  const pending = async () => (await reports()(db, { kind: 'pending', scope })).items[0]
  const { eventId, version, observedAt } = await pending()
  db.db.exec("UPDATE messages SET read=1,whole_offer_operation_id='op' WHERE id='mail'")
  const receive = () =>
    reports()(db, {
      kind: 'receive',
      eventId,
      version,
      sessionId,
      scope,
      operationId: 'op',
      acceptedAt: observedAt
    })
  await receive()
  expect(await sweep(true)).toEqual([])
  expect((await items().get(uid, true))?.status).toBe('done')
  expect(await receive()).toMatchObject({
    handledAt: null,
    escalatedAt: null,
    dueAt: observedAt + 900000
  })
  db.db.exec('UPDATE worker_report_receipts SET due_at=1')
  const alerts = await sweep(true)
  expect(alerts).toHaveLength(1)
  expect(await receive()).toMatchObject({ handledAt: null, escalatedAt: expect.any(Number) })
  expect(await sweep(true)).toEqual(alerts)
  await items().ownerStatus({ uids: [alerts[0].uid], to: 'done' }, { kind: 'owner' })
  expect(await sweep(true)).toEqual([])
  expect(await pending()).toBeUndefined()
})
