import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it } from 'vitest'
import { makeTestBot } from '../../../bots/bot.test-fixture'
import { inProcessBotsDbWorkerClient } from '../../../bots/bot-work-worker.test-fixture'
import { reconcileBotReports } from '../../../bots/bot-worker-reports'
import { closeBotsDbStores } from '../../../bots/db-worker/bots-db-worker-entry'
import type { OrcaRuntimeService } from '../../orca-runtime'
import type { DispatchCreator } from '../db/dispatch-depth'
import { OrchestrationDb } from '../db/orchestration-db'
import { retireCoordinatorPaneRuns } from '../db/runs/retired-coordinator-runs'
import { runBotHomeCommand } from '../db/bot-home/events'
import type { BotHomeEvent } from '../db/bot-home/event-types'
import { runWorkerReportCommand } from '../db/worker-reports/worker-report-store'
import { isOrcaSessionId } from '../../../../shared/agent-session/identity/orca-session-address'
import { botReportFacts } from './bot-report-facts'
import { workerReportClient } from './report-client'

const bot = makeTestBot({
  surface: 'tui',
  agent: 'omp',
  paused: true,
  generation: 8,
  chatSessionId: 'owner-chat'
})
const creator = {
  kind: 'terminal',
  starter: 'owner',
  paneKey: 'tab:pane',
  handle: 'coordinator',
  processIncarnation: 'original',
  botHome: { botId: bot.id, generation: 2, incarnation: 'original' }
} as const
const caller = { botId: bot.id, generation: 8, incarnation: 'restarted', handle: 'resumed' }
let dir: string
let db: OrchestrationDb
let runId: string
let client: ReturnType<typeof inProcessBotsDbWorkerClient>

function open() {
  db = new OrchestrationDb(join(dir, 'orchestration.sqlite'))
  client = inProcessBotsDbWorkerClient()
}
function close() {
  client.dispose()
  closeBotsDbStores()
  db.close()
}
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'worker-home-'))
  open()
  runId = db.createRun({
    objective: 'Review',
    coordinatorHandle: creator.handle,
    coordinatorPaneKey: creator.paneKey
  }).id
})
afterEach(() => {
  close()
  rmSync(dir, { recursive: true, force: true })
})

function start(origin: DispatchCreator = creator) {
  return db.createStartingWorkerDispatch({
    creator: origin,
    taskSpec: 'Review',
    taskRunId: runId,
    maxDepth: 3,
    startOptions: {}
  }).dispatch
}

function report(
  outcome: 'succeeded' | 'failed',
  origin: DispatchCreator = creator,
  dispatch = start(origin)
) {
  db.insertMessage({
    id: 'message',
    runId,
    senderDispatchId: dispatch.id,
    from: `dispatch:${dispatch.id}`,
    to: `run:${runId}`,
    type: 'worker_done',
    subject: 'Review',
    body: 'All findings',
    payload: JSON.stringify({ dispatchId: dispatch.id, taskId: dispatch.task_id, outcome })
  })
  expect(
    db.settleWorkerReport({
      dispatchId: dispatch.id,
      taskId: dispatch.task_id,
      outcome,
      result: 'Report'
    })
  ).toMatchObject({ action: 'settled' })
  return dispatch
}

async function sweep() {
  const store = client.items(join(dir, 'items.sqlite'))
  const runtime = {
    getOrchestrationDb: () => db,
    workerReports: workerReportClient(client),
    bots: { list: () => [bot], enabled: () => false },
    botItems: {
      existingStore: async () => store,
      store: () => store,
      numbers: { saw() {} },
      changed() {}
    }
  }
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: paused host uses the real orchestration and Items DB workers without a window.
  await reconcileBotReports(runtime as unknown as OrcaRuntimeService, db, () => true)
}

function claim() {
  const event = runBotHomeCommand(db.db, { kind: 'head', botId: bot.id })
  if (!event || typeof event !== 'object' || !('id' in event)) {
    throw new Error('Expected a pending worker message')
  }
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: claim returns the row of the current head.
  return runBotHomeCommand(db.db, {
    kind: 'claim',
    caller,
    id: String(event.id),
    attempt: 0
  }) as BotHomeEvent
}

function ack(event: BotHomeEvent) {
  return runBotHomeCommand(db.db, { kind: 'ack', id: event.id, attempt: event.attempt, caller })
}
function receipt() {
  return db.db
    .prepare(`SELECT kind,received_at,handled_at,version,operation_id,escalated_at
    FROM worker_report_receipts`)
    .get()
}

it.each(['succeeded', 'failed'] as const)(
  'requires complete current evidence for a %s dispatch after restart',
  async (outcome) => {
    const dispatch = report(outcome)
    expect(db.getUndeliveredUnreadMessages(`run:${runId}`)).toEqual([])
    await sweep()
    const event = claim()
    expect(JSON.parse(event.body)).toMatchObject({
      runId,
      dispatchId: dispatch.id,
      body: 'All findings',
      kind: outcome
    })
    expect(
      runBotHomeCommand(db.db, {
        kind: 'ack',
        id: event.id,
        attempt: event.attempt,
        caller: { botId: bot.id, incarnation: 'original', generation: 2, handle: 'coordinator' }
      })
    ).toBeNull()
    await sweep()
    expect(receipt()).toMatchObject({ received_at: null, handled_at: null })
    expect(db.getMessageById('message')?.read).toBe(0)
    const acceptedAt = ack(event)
    expect(acceptedAt).toBeTypeOf('number')
    close()
    open()
    await sweep()
    const result = receipt()
    expect(result).toMatchObject({
      received_at: acceptedAt,
      handled_at: null,
      operation_id: event.operationId
    })
    expect(db.getMessageById('message')?.read).toBe(1)
    await sweep()
    expect(receipt()).toEqual(result)
  }
)

const mailbox = () => db.getUndeliveredUnreadMessages(`run:${runId}`).map(({ id }) => id)
const home = (address: string) => runBotHomeCommand(db.db, { kind: 'home', botId: bot.id, address })
const inbox = () => db.db.prepare('SELECT state FROM bot_home_events').all()
/** What a host does for every coordinator pane whose process ends. */
const exit = () => retireCoordinatorPaneRuns(db, creator.paneKey)

it.each(['succeeded', 'failed'] as const)(
  'delivers and receives a %s report after the Bot terminal exits',
  async (outcome) => {
    const dispatch = start()
    exit()
    report(outcome, creator, dispatch)
    await sweep()
    const event = claim()
    expect(JSON.parse(event.body)).toMatchObject({ dispatchId: dispatch.id, kind: outcome })
    const acceptedAt = ack(event)
    await sweep()
    expect(receipt()).toMatchObject({ received_at: acceptedAt, operation_id: event.operationId })
    expect(db.getMessageById('message')?.read).toBe(1)
  }
)

it('alerts the owner about a failed report no Home received after an exit', async () => {
  const dispatch = start()
  exit()
  report('failed', creator, dispatch)
  db.db.exec('UPDATE worker_report_receipts SET due_at=0')
  await sweep()
  expect(receipt()?.escalated_at).toBeTypeOf('number')
})

it.each([
  ['its resumed terminal', { coordinatorHandle: 'resumed', coordinatorPaneKey: creator.paneKey }],
  ['a reopened terminal', { coordinatorHandle: 'reopened', coordinatorPaneKey: 'tab:reopened' }],
  ['its Chat after a switch', { coordinatorOrcaSessionId: 'owner-chat' }]
] as const)('keeps a report through an exit when %s takes the Run back', async (_name, next) => {
  const dispatch = start()
  exit()
  home('tab:reopened')
  home('owner-chat')
  home(creator.paneKey)
  db.bindRun({
    runId,
    coordinatorHandle: null,
    coordinatorPaneKey: null,
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the table holds one valid session id among terminal bindings.
    ...(next as Partial<Parameters<OrchestrationDb['bindRun']>[0]>)
  })
  report('succeeded', creator, dispatch)
  expect(mailbox()).toEqual([])
  await sweep()
  const event = claim()
  expect(ack(event)).toBeTypeOf('number')
  await sweep()
  expect(receipt()?.received_at).toBeTypeOf('number')
})

it('records a Worker the resumed terminal starts while its Run still names the old process', async () => {
  const resumed = {
    ...creator,
    handle: 'resumed',
    processIncarnation: 'restarted',
    botHome: { botId: bot.id, generation: 8, incarnation: 'restarted' }
  } as const
  const dispatch = report('succeeded', resumed)
  await sweep()
  expect(JSON.parse(claim().body)).toMatchObject({ dispatchId: dispatch.id })
})

it('gives the report to another coordinator that takes the Run over, for good', async () => {
  const dispatch = start()
  exit()
  db.bindRun({ runId, coordinatorHandle: 'other', coordinatorPaneKey: 'tab:other' })
  report('failed', creator, dispatch)
  await sweep()
  expect(inbox()).toEqual([])
  expect(mailbox()).toEqual(['message'])
  retireCoordinatorPaneRuns(db, 'tab:other')
  await sweep()
  expect(inbox()).toEqual([])
  home(creator.paneKey)
  db.bindRun({ runId, coordinatorHandle: 'resumed', coordinatorPaneKey: creator.paneKey })
  await sweep()
  expect(inbox()).toEqual([])
  expect(mailbox()).toEqual(['message'])
})

it('does not queue a report that Chat already read, and withdraws one read before its receipt', async () => {
  const sessionId = 'owner-chat'
  if (!isOrcaSessionId(sessionId)) {
    throw new Error('Expected a valid session')
  }
  db.bindRun({
    runId,
    coordinatorHandle: null,
    coordinatorPaneKey: null,
    coordinatorOrcaSessionId: sessionId
  })
  report('succeeded', { kind: 'session', orcaSessionId: sessionId, starter: 'owner' })
  db.markAsRead(['message'], { kind: 'session', sessionId })
  await sweep()
  expect(inbox()).toEqual([])
  db.db.exec('UPDATE messages SET read=0')
  await sweep()
  const event = claim()
  db.markAsRead(['message'], { kind: 'session', sessionId })
  expect(ack(event)).toBeNull()
  await sweep()
  expect(inbox()).toEqual([{ state: 'cancelled' }])
})

it.each([
  "UPDATE runs SET consumer_generation=consumer_generation+1, coordinator_handle='replacement', coordinator_pane_key='tab:other'",
  'UPDATE bot_home_dispatches SET run_generation=run_generation-1',
  "UPDATE bot_home_dispatches SET creator_incarnation='replacement'",
  "UPDATE dispatch_contexts SET creator_dispatch_id='parent'",
  "UPDATE dispatch_contexts SET starter_person='other'",
  "UPDATE messages SET to_handle='run:other'",
  "UPDATE messages SET delivery_contract='audit_only'",
  "UPDATE messages SET body='Revised'",
  'UPDATE worker_report_receipts SET version=version+1',
  "UPDATE bot_home_events SET digest='invalid'",
  'UPDATE bot_home_events SET accepted_at=0',
  'UPDATE bot_home_events SET accepted_at=9007199254740991',
  'DELETE FROM message_dispatch_provenance'
])('rejects an earlier acknowledgement after %s', async (sql) => {
  report('failed')
  await sweep()
  const event = claim()
  expect(ack(event)).toBeTypeOf('number')
  db.db.exec(sql)
  await sweep()
  expect(receipt()?.received_at).toBeNull()
  expect(db.getMessageById('message')?.read).toBe(0)
})

it('receives an archived owner Chat dispatch through its new terminal without a live Chat', async () => {
  const sessionId = 'owner-chat'
  if (!isOrcaSessionId(sessionId)) {
    throw new Error('Expected a valid session')
  }
  db.db
    .prepare(`UPDATE runs SET coordinator_handle=NULL, coordinator_pane_key=NULL,
    coordinator_karas_session_id=?, coordinator_karas_session_id_generation=consumer_generation`)
    .run(sessionId)
  report('succeeded', { kind: 'session', orcaSessionId: sessionId, starter: 'owner' })
  await sweep()
  const event = claim()
  expect(botReportFacts(db.db, [event.sourceKey])[0]).toMatchObject({ sessionId, terminal: null })
  const acceptedAt = ack(event)
  expect(acceptedAt).toBeTypeOf('number')
  await sweep()
  expect(receipt()?.received_at).toBe(acceptedAt)
})

it.each(['succeeded', 'failed'] as const)(
  'retires a provisional failure when a definitive %s report arrives',
  async (outcome) => {
    const dispatch = start()
    db.db.exec(`UPDATE dispatch_contexts SET failure_count=2, status='dispatched';
    UPDATE worker_dispatches SET state='ready'`)
    db.failDispatch(dispatch.id, 'agent_prompt_stalled', { workerProcessExited: true })
    runWorkerReportCommand(db.db, { kind: 'recover' })
    await sweep()
    const pending = claim()
    db.insertMessage({
      id: 'replacement',
      runId,
      senderDispatchId: dispatch.id,
      from: `dispatch:${dispatch.id}`,
      to: `run:${runId}`,
      type: 'worker_done',
      subject: 'Final',
      body: 'Definitive report',
      payload: JSON.stringify({ dispatchId: dispatch.id, taskId: dispatch.task_id, outcome })
    })
    expect(
      db.settleWorkerReport({
        dispatchId: dispatch.id,
        taskId: dispatch.task_id,
        outcome,
        result: 'Definitive report'
      })
    ).toMatchObject({ action: 'settled' })
    expect(ack(pending)).toBeNull()
    await sweep()
    const current = claim()
    expect(current.messageId).toBe('replacement')
    expect(current.sourceKey).not.toBe(pending.sourceKey)
    const acceptedAt = ack(current)
    expect(acceptedAt).toBeTypeOf('number')
    await sweep()
    expect(receipt()).toMatchObject({ kind: outcome, received_at: acceptedAt, handled_at: null })
  }
)

it('does not give an ordinary terminal or a shared caller a Bot mailbox', async () => {
  const ordinary = start({ ...creator, botHome: undefined })
  const shared = start({ ...creator, starter: 'other' })
  db.completeDispatch(ordinary.id)
  db.completeDispatch(shared.id)
  expect(db.db.prepare('SELECT dispatch_id FROM bot_home_dispatches').all()).toEqual([])
  await sweep()
  expect(db.db.prepare('SELECT id FROM bot_home_events').all()).toEqual([])
})

it('keeps the acceptance through an alert and rolls back the mailbox on a receipt write failure', async () => {
  report('failed')
  await sweep()
  const event = claim()
  db.db.exec('UPDATE worker_report_receipts SET due_at=0')
  await sweep()
  expect(receipt()?.escalated_at).toBeTypeOf('number')
  const acceptedAt = ack(event)
  expect(acceptedAt).toBeTypeOf('number')
  const [fact] = botReportFacts(db.db, [event.sourceKey])
  const command = {
    kind: 'receive',
    scope: fact.terminal!,
    homeBotId: bot.id,
    eventId: event.sourceKey,
    version: fact.version,
    operationId: event.operationId,
    acceptedAt: Number(acceptedAt)
  } as const
  expect(() => runWorkerReportCommand(db.db, { ...command, version: 1 })).toThrow(/version/)
  expect(() => runWorkerReportCommand(db.db, { ...command, operationId: 'other' })).toThrow(
    /consumption/
  )
  expect(() =>
    runWorkerReportCommand(db.db, {
      ...command,
      scope: { ...command.scope, creatorIncarnation: 'other' }
    })
  ).toThrow(/not found/)
  db.db
    .exec(`CREATE TEMP TRIGGER fail_receipt BEFORE UPDATE OF received_at ON worker_report_receipts
    BEGIN SELECT RAISE(ABORT, 'write failed'); END;`)
  expect(() => runWorkerReportCommand(db.db, command)).toThrow(/write failed/)
  expect(db.getMessageById('message')?.read).toBe(0)
  db.db.exec('DROP TRIGGER temp.fail_receipt')
  await sweep()
  expect(receipt()).toMatchObject({ received_at: acceptedAt, escalated_at: null, handled_at: null })
})
