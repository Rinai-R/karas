import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it } from 'vitest'
import { inProcessBotsDbWorkerClient } from '../../../bots/bot-work-worker.test-fixture'
import { closeBotsDbStores } from '../../../bots/db-worker/bots-db-worker-entry'
import { OrchestrationDb } from '../db/orchestration-db'
import {
  nextWorkerPresence,
  writeWorkerPresence
} from '../db/worker-presence/worker-presence-store'
import { workerReportClient } from './report-client'
import { recoverWorkerReports } from './recovery'

let directory: string
let db: OrchestrationDb
let client: ReturnType<typeof inProcessBotsDbWorkerClient>
let reports: ReturnType<typeof workerReportClient>

function open() {
  db = new OrchestrationDb(join(directory, 'orchestration.sqlite'))
  client = inProcessBotsDbWorkerClient()
  reports = workerReportClient(client)
}
function close() {
  client.dispose()
  closeBotsDbStores()
  db.close()
}

beforeEach(() => {
  directory = mkdtempSync(join(tmpdir(), 'report-recovery-'))
  open()
})
afterEach(() => {
  close()
  rmSync(directory, { recursive: true, force: true })
})

it('reclaims unfinished observations across a crash, discarding only superseded generations', async () => {
  const observation = {
    dispatchId: 'd',
    remote: false,
    from: 'worker',
    sessionId: 's',
    requestId: 'r',
    agent: 'pi',
    generation: null
  }
  const record = { kind: 'record', observation, lease: 'one', retryAt: 9000 } as const
  const sequence = await reports(db, record)
  expect(sequence).toEqual(expect.any(Number))
  expect(await reports(db, record)).toBe(sequence)
  expect(await reports(db, { kind: 'scan', now: 1, lease: 'one' })).toEqual([])
  close()
  open()
  const scan = { kind: 'scan', lease: 'two', now: 2 } as const
  expect(await reports(db, scan)).toEqual([{ sequence, observation }])
  const current = { kind: 'current', sequence: sequence! } as const
  expect(await reports(db, current)).toBe(true)
  writeWorkerPresence(
    db,
    'd',
    nextWorkerPresence(null, { presence: 'working', fence: 'new turn', report: null })
  )
  expect(await reports(db, current)).toBe(false)
  expect(await reports(db, record)).toBeNull()
  await reports(db, {
    kind: 'checkpoint',
    lease: 'two',
    finished: [sequence!],
    retry: [],
    retryAt: 0
  })
  expect(await reports(db, scan)).toEqual([])
})

it('redrives the original unread failure after a lost wake without starting a worker', async () => {
  db.db.exec(`
    INSERT INTO runs(id, objective, coordinator_karas_session_id, coordinator_karas_session_id_generation)
      VALUES ('run', 'test', 'creator', 0);
    INSERT INTO tasks(id, run_id, spec, status) VALUES ('task', 'run', 'test', 'dispatched');
    INSERT INTO dispatch_contexts(id,run_id,task_id,status,creator_karas_session_id,origin_ref)
      VALUES ('first','run','task','dispatched','creator','item');
    INSERT INTO worker_dispatches(dispatch_id,state) VALUES ('first','ready');
  `)
  const to = 'run:run'
  db.insertMessage({
    id: 'report',
    runId: 'run',
    from: 'dispatch:first',
    to,
    senderDispatchId: 'first',
    subject: 'Failed',
    type: 'escalation',
    payload: JSON.stringify({ dispatchId: 'first', outcome: 'failed' })
  })
  db.failDispatch('first', 'exit', { workerProcessExited: true })
  const host = {
    workerReports: reports,
    notifyMessageArrived: () => {
      throw new Error('wake lost')
    },
    getWorkerTurnStopReportDeps: () => ({
      getDb: () => db,
      isWaitingForMail: () => false,
      notify: () => {
        throw new Error('unexpected replay')
      }
    })
  }
  await recoverWorkerReports(host, db, () => true)
  close()
  open()
  const wakes: string[] = []
  await recoverWorkerReports(
    {
      ...host,
      workerReports: reports,
      notifyMessageArrived: (handle: string) => {
        wakes.push(handle)
      }
    },
    db,
    () => true
  )
  expect(wakes).toEqual([to])
  expect(db.getUnreadRunMailbox('run', 20, ['escalation']).map((m) => m.id)).toEqual(['report'])
  expect(db.db.prepare('SELECT id FROM dispatch_contexts').all()).toEqual([{ id: 'first' }])
  const page = await reports(db, { kind: 'pending', scope: { host: true } })
  expect(page.items).toMatchObject([
    { kind: 'failed', dispatchId: 'first', receivedAt: null, handledAt: null }
  ])
})
