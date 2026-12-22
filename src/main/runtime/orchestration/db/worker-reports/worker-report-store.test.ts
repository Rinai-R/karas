import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { OrchestrationDb } from '../orchestration-db'
import { runWorkerReportCommand } from './worker-report-store'
import { bindReportBot, botReportFacts } from '../../worker-reports/bot-report-facts'

function pending() {
  const page = runWorkerReportCommand(store.db, { kind: 'pending', scope })
  if (!('items' in page)) {
    throw new Error('Expected a report page')
  }
  return page.items
}

const started = '2026-02-01T00:00:00.000Z'
const scope = { runId: 'run', creatorSessionId: 'creator' }
let store: OrchestrationDb

function start(id: string): void {
  store.db
    .prepare(
      `INSERT INTO dispatch_contexts
         (id, run_id, task_id, status, creator_karas_session_id, origin_ref, dispatched_at)
       VALUES (?, 'run', 'task', 'dispatched', 'creator', 'item', ?)`
    )
    .run(id, started)
  store.db.prepare("INSERT INTO worker_dispatches(dispatch_id, state) VALUES (?, 'ready')").run(id)
}

function send(id: string, outcome?: 'failed'): void {
  store.insertMessage({
    id,
    runId: scope.runId,
    from: 'dispatch:first',
    to: 'run:run',
    senderDispatchId: 'first',
    subject: 'Report',
    type: 'escalation',
    payload: JSON.stringify({
      dispatchId: 'first',
      sessionId: 'worker',
      requestId: id,
      turnOutcome: 'failure',
      failureKind: 'notSignedIn',
      outcome
    })
  })
}

function openReports() {
  return store.db
    .prepare(
      `SELECT dispatch_id, kind, reason, message_id, stop_requested_at FROM worker_report_receipts
        WHERE handled_at IS NULL ORDER BY dispatch_id`
    )
    .all()
}

describe('worker report receipts', () => {
  beforeEach(() => {
    store = new OrchestrationDb(':memory:')
    store.db.exec(`
      INSERT INTO runs(id, objective, coordinator_karas_session_id, coordinator_karas_session_id_generation)
        VALUES ('run', 'test', 'creator', 0);
      INSERT INTO tasks(id, run_id, spec, status) VALUES ('task', 'run', 'test', 'dispatched');
    `)
    start('first')
  })

  afterEach(() => store.close())

  it('keeps one failed attempt and its mail across duplicate writes, late reports and a retry', () => {
    send('failure', 'failed')
    store.failDispatch('first', 'private reason', { workerProcessExited: true })
    store.failDispatch('first', 'duplicate')
    start('retry')
    store.completeDispatch('first')
    send('late')
    store.recordHeartbeat('first', '2026-02-02T00:00:00Z')
    expect(openReports()).toMatchObject([
      { dispatch_id: 'first', kind: 'failed', message_id: 'failure' }
    ])
    expect(store.getDispatchContextById('retry')?.status).toBe('dispatched')
  })

  it('keeps cancellation intent through an ambiguous stop and a proved exit', () => {
    store.beginWorkerStop('first', 'runtime')
    store.markWorkerStopUnknown('first', 'disconnected')
    expect(openReports()).toMatchObject([
      { kind: 'unknown', stop_requested_at: expect.any(Number) }
    ])
    store.failDispatch('first', 'exit', { workerProcessExited: true })
    expect(openReports()).toMatchObject([
      { kind: 'cancelled', stop_requested_at: expect.any(Number) }
    ])
  })

  it('keeps an old unresolved stop unconfirmed across scans without guessing an owner', () => {
    store.db.exec(`
      DROP TRIGGER temp.worker_report_state_change;
      DELETE FROM worker_report_origins;
      UPDATE worker_dispatches SET state = 'stop_unknown', updated_at = '${started}';
    `)
    const scan = { kind: 'recover' as const }
    runWorkerReportCommand(store.db, scan)
    runWorkerReportCommand(store.db, scan)
    expect(openReports()).toMatchObject([
      { kind: 'unknown', reason: 'stop_unknown', stop_requested_at: Date.parse(started) }
    ])
    expect(pending()).toEqual([])
  })

  it('captures a blocked remote turn without settling it, including rollback', () => {
    store.db.exec('BEGIN')
    send('blocked')
    expect(openReports()).toMatchObject([
      { kind: 'blocked', message_id: 'blocked', reason: 'notSignedIn' }
    ])
    store.db.exec('ROLLBACK')
    expect(openReports()).toEqual([])
    expect(store.getDispatchContextById('first')?.status).toBe('dispatched')
  })

  it('separates unknown episodes with evidence and never settles a quiet worker', () => {
    const now = Date.parse(started) + 60_000
    const scan = { kind: 'recover' as const, now, staleAfterMs: 30_000 }
    runWorkerReportCommand(store.db, scan)
    const first = pending()[0]
    expect(first).toMatchObject({
      kind: 'unknown',
      episode: 1,
      lastEvidenceAt: Date.parse(started)
    })
    runWorkerReportCommand(store.db, scan)
    expect(pending()).toEqual([first])
    store.recordHeartbeat('first', new Date(now).toISOString())
    expect(pending()).toEqual([])
    runWorkerReportCommand(store.db, { ...scan, now: now + 60_000 })
    expect(pending()).toMatchObject([{ kind: 'unknown', episode: 2, lastEvidenceAt: now }])
    expect(store.getDispatchContextById('first')?.status).toBe('dispatched')
  })

  it('times out old working evidence without killing the process and clears on fresh observation', () => {
    const now = Date.parse(started) + 60_000
    const scan = { kind: 'recover' as const, now, staleAfterMs: 30_000 }
    store.db
      .prepare(`INSERT INTO worker_presence(dispatch_id,presence,generation,updated_at)
      VALUES ('first','working',1,?)`)
      .run(started)
    runWorkerReportCommand(store.db, scan)
    expect(pending()).toMatchObject([{ kind: 'unknown' }])
    store.db
      .prepare(`INSERT INTO attempt_observation_facts
        (id, dispatch_id, task_id, sequence, authority_id, authority_clock, facet, payload, home_received_at)
        VALUES ('obs','first','task',1,'home','home','liveness','{"status":"live","ptyIds":[]}',?)`)
      .run(now)
    runWorkerReportCommand(store.db, scan)
    expect(pending()).toEqual([])
    expect(store.getDispatchContextById('first')?.status).toBe('dispatched')
  })

  it('rescans missed settlements and skips pre-install history without resetting the deadline', () => {
    store.db.exec(`
      DROP TRIGGER temp.worker_report_terminal_update;
      UPDATE dispatch_contexts SET status = 'failed', completed_at = '${started}' WHERE id = 'first';
      DROP TRIGGER temp.worker_report_terminal_insert;
      DROP TRIGGER temp.worker_report_origin;
      INSERT INTO dispatch_contexts(id,run_id,task_id,status,completed_at)
        VALUES ('archived','run','task','completed','${started}');
    `)
    const recover = { kind: 'recover' as const, limit: 1 }
    runWorkerReportCommand(store.db, recover)
    runWorkerReportCommand(store.db, recover)
    const page = { kind: 'pending' as const, scope: { host: true as const } }
    const saved = runWorkerReportCommand(store.db, page)
    expect(saved).toMatchObject({ items: [{ kind: 'failed', dispatchId: 'first' }] })
    runWorkerReportCommand(store.db, recover)
    runWorkerReportCommand(store.db, recover)
    expect(runWorkerReportCommand(store.db, page)).toEqual(saved)
  })

  it('pairs mail written after settlement and pages each report once', () => {
    store.failDispatch('first', 'exit', { workerProcessExited: true })
    send('after', 'failed')
    start('second')
    store.completeDispatch('second')
    const command = { kind: 'pending' as const, scope, limit: 1 }
    const page = runWorkerReportCommand(store.db, command)
    if (!('items' in page) || !page.nextCursor) {
      throw new Error('Missing report cursor')
    }
    const last = runWorkerReportCommand(store.db, { ...command, cursor: page.nextCursor })
    if (!('items' in last)) {
      throw new Error('Expected a report page')
    }
    expect(last.nextCursor).toBeNull()
    expect([...page.items, ...last.items]).toEqual(pending())
    expect(pending().find((item) => item.kind === 'failed')?.messageId).toBe('after')
  })

  it('binds a late provenance row and never wakes a replacement parent', () => {
    store.db.exec(`
      UPDATE dispatch_contexts SET assignee_karas_session_id = 'parent' WHERE id = 'first';
      INSERT INTO dispatch_contexts(id, run_id, task_id, status, creator_dispatch_id, creator_karas_session_id)
        VALUES ('helper','run','task','dispatched','first','parent');
      INSERT INTO messages(id, run_id, from_handle, to_handle, type, subject, payload)
        VALUES ('help','run','dispatch:helper','dispatch:first','escalation','problem',
          '{"dispatchId":"helper","turnOutcome":"failure"}');
      INSERT INTO message_dispatch_provenance(message_id, dispatch_id, task_id)
        VALUES ('help','helper','task');
    `)
    const page = { kind: 'pending' as const, scope: { runId: 'run', creatorSessionId: 'parent' } }
    expect(runWorkerReportCommand(store.db, page)).toMatchObject({ items: [{ messageId: 'help' }] })
    expect(pending()).toEqual([])
    const recover = { kind: 'recover' as const }
    expect(runWorkerReportCommand(store.db, recover)).toMatchObject({
      mailboxes: ['dispatch:first']
    })
    store.db.exec("UPDATE dispatch_contexts SET consumer_generation = 1 WHERE id = 'first'")
    expect(runWorkerReportCommand(store.db, recover)).toMatchObject({ mailboxes: [] })
  })

  it('does not warn on a valid prompt wait', () => {
    store.db.exec(
      "INSERT INTO worker_presence(dispatch_id,presence,generation) VALUES ('first','prompt',1)"
    )
    runWorkerReportCommand(store.db, { kind: 'recover', now: Date.parse(started) + 86_400_000 })
    expect(pending()).toEqual([])
  })

  it('repairs missing mail once and skips a rebound coordinator', () => {
    store.failDispatch('first', 'private error', { workerProcessExited: true })
    const scan = { kind: 'recover' as const }
    expect(runWorkerReportCommand(store.db, scan)).toMatchObject({ mailboxes: ['run:run'] })
    const event = pending()[0]
    expect(event.messageId).toBeTruthy()
    expect(JSON.stringify(store.getMessageById(String(event.messageId)))).not.toContain(
      'private error'
    )
    runWorkerReportCommand(store.db, scan)
    expect(pending()).toEqual([event])
    expect(store.db.prepare('SELECT id FROM messages').all()).toEqual([{ id: event.messageId }])
    start('retry')
    store.db.exec("UPDATE runs SET consumer_generation = 1 WHERE id = 'run'")
    store.failDispatch('retry', 'another error', { workerProcessExited: true })
    expect(runWorkerReportCommand(store.db, scan)).toMatchObject({ mailboxes: [] })
    expect(pending().find((item) => item.dispatchId === 'retry')?.messageId).toBeNull()
  })

  it('pins the original Bot through offline delivery and retires its alert on cancellation', () => {
    send('blocked')
    const { eventId } = pending()[0]
    expect(bindReportBot(store.db, 'first', 'other', 'foreign')).toBe(false)
    expect(bindReportBot(store.db, 'first', 'creator', 'original')).toBe(true)
    expect(bindReportBot(store.db, 'first', 'creator', 'replacement')).toBe(false)
    const facts = () => botReportFacts(store.db, [eventId])
    store.db.exec("UPDATE messages SET whole_offer_operation_id='op' WHERE id='blocked'")
    expect(facts()).toMatchObject([{ botId: 'original', operationId: null, retryId: null }])
    store.db.exec("UPDATE messages SET read=1 WHERE id='blocked'")
    expect(facts()).toMatchObject([{ operationId: 'op' }])
    store.db.exec("UPDATE worker_dispatches SET state='stopping' WHERE dispatch_id='first'")
    expect(facts()).toEqual([])
    expect(store.db.prepare('SELECT id FROM dispatch_contexts').all()).toEqual([{ id: 'first' }])
  })

  it('allows explicit owner closure without manufacturing a Bot receipt', () => {
    send('blocked')
    const { eventId, version } = pending()[0]
    const action = {
      kind: 'resolve' as const,
      scope,
      eventId,
      version,
      actionRef: 'item:example:1',
      ownerDecision: true
    }
    const resolved = runWorkerReportCommand(store.db, action)
    expect(resolved).toMatchObject({ handledAt: expect.any(Number), receivedAt: null })
    expect(runWorkerReportCommand(store.db, action)).toEqual(resolved)
    expect(botReportFacts(store.db, [eventId])).toEqual([])
  })
  it('checks original scope, consumed operations and versions independently of escalation', () => {
    send('blocked')
    const other = { ...scope, creatorSessionId: 'other' }
    expect(runWorkerReportCommand(store.db, { kind: 'pending', scope: other })).toMatchObject({
      items: []
    })
    const { eventId, version } = pending()[0]
    const receive = {
      kind: 'receive' as const,
      eventId,
      version,
      scope,
      sessionId: 'creator',
      operationId: 'op'
    }
    const resolve = { kind: 'resolve' as const, eventId, version, scope, actionRef: 'action' }
    const escalate = { kind: 'escalate' as const, eventId, version }
    store.db.exec("UPDATE messages SET whole_offer_operation_id = 'op' WHERE id = 'blocked'")
    expect(() => runWorkerReportCommand(store.db, receive)).toThrow(/consumption/)
    expect(() => runWorkerReportCommand(store.db, resolve)).toThrow(/disposition/)
    expect(() => runWorkerReportCommand(store.db, escalate)).toThrow(/overdue/)
    store.db.exec("UPDATE messages SET read = 1 WHERE id = 'blocked'")
    expect(() => runWorkerReportCommand(store.db, { ...receive, scope: other })).toThrow(
      /not found/
    )
    expect(() => runWorkerReportCommand(store.db, { ...receive, sessionId: 'other' })).toThrow(
      /recipient/
    )
    expect(() => runWorkerReportCommand(store.db, { ...receive, operationId: 'wrong' })).toThrow(
      /consumption/
    )
    const received = runWorkerReportCommand(store.db, receive)
    expect(received).toMatchObject({ version: 2, receivedAt: expect.any(Number), handledAt: null })
    expect(runWorkerReportCommand(store.db, receive)).toEqual(received)
    expect(() => runWorkerReportCommand(store.db, resolve)).toThrow(/version/)
    store.db.exec('UPDATE worker_report_receipts SET due_at = 1')
    expect(runWorkerReportCommand(store.db, { kind: 'recover' })).toMatchObject({
      overdue: [{ eventId }]
    })
    const overdue = { ...escalate, version: 2 }
    const escalated = runWorkerReportCommand(store.db, overdue)
    expect(escalated).toMatchObject({
      version: 3,
      escalatedAt: expect.any(Number),
      handledAt: null
    })
    expect(runWorkerReportCommand(store.db, overdue)).toEqual(escalated)
    const disposition = { ...resolve, version: 3 }
    const handled = runWorkerReportCommand(store.db, disposition)
    expect(handled).toMatchObject({
      version: 4,
      dispositionRef: 'action',
      handledAt: expect.any(Number)
    })
    expect(runWorkerReportCommand(store.db, disposition)).toEqual(handled)
    expect(pending()).toEqual([])
  })

  it('does not infer failure from a heartbeat or report after a transaction abort', () => {
    store.recordHeartbeat('first', started)
    store.db.exec('BEGIN')
    store.completeDispatch('first')
    expect(openReports()).toMatchObject([{ kind: 'succeeded' }])
    store.db.exec('ROLLBACK')
    expect(openReports()).toEqual([])
  })
})
