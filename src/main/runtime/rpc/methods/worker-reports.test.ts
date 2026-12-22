import { describe, expect, it } from 'vitest'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { inProcessBotsDbWorkerClient } from '../../../bots/bot-work-worker.test-fixture'
import { closeBotsDbStores } from '../../../bots/db-worker/bots-db-worker-entry'
import { OrchestrationDb } from '../../orchestration/db/orchestration-db'
import { OrcaRuntimeService } from '../../orca-runtime'
import { eraseRpcMethods, type RpcContext } from '../core'
import { workerReportContext, WORKER_REPORT_METHODS } from './worker-reports'

function invoke(name: string, params: unknown, ctx: RpcContext) {
  const method = eraseRpcMethods(WORKER_REPORT_METHODS).find(
    (m) => m.name === `workerReports.${name}`
  )!
  return method.handler(method.params!.parse(params), ctx)
}

describe('private report authority', () => {
  const runtime = new OrcaRuntimeService(null)
  const event = { eventId: 'report', version: 1 }
  const scope = { runId: 'run', creatorSessionId: 'owner' }
  it('commits only matching consumption and disposition, including duplicate delivery', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'private-reports-'))
    const db = new OrchestrationDb(join(dir, 'db.sqlite'))
    const client = inProcessBotsDbWorkerClient()
    class ReportRuntime extends OrcaRuntimeService {
      protected override createBotsDbWorkerClient() {
        return client
      }
    }
    const local = new ReportRuntime(null)
    try {
      local.setOrchestrationDb(db)
      db.db.exec(`
        INSERT INTO runs(id,objective,coordinator_karas_session_id,coordinator_karas_session_id_generation) VALUES ('run','proof','owner',0);
        INSERT INTO tasks(id,run_id,spec,status) VALUES ('task','run','proof','dispatched');
        INSERT INTO dispatch_contexts(id,run_id,task_id,status,creator_karas_session_id)
          VALUES ('attempt','run','task','dispatched','owner')`)
      db.insertMessage({
        id: 'mail',
        runId: 'run',
        senderDispatchId: 'attempt',
        from: 'dispatch:attempt',
        to: 'run:run',
        type: 'escalation',
        subject: 'Failure',
        payload: JSON.stringify({ dispatchId: 'attempt', outcome: 'failed' })
      })
      db.failDispatch('attempt', 'refused', { workerProcessExited: true })
      db.db.exec("UPDATE messages SET whole_offer_operation_id='op', read=1 WHERE id='mail'")
      const {
        items: [item]
      } = await local.workerReports(db, { kind: 'pending', scope })
      const change = { eventId: item.eventId, version: item.version }
      const proof = workerReportContext(local, {
        kind: 'consumed',
        scope,
        eventId: item.eventId,
        sessionId: 'owner',
        operationId: 'op'
      })
      const receive = () => invoke('receive', { ...change, operationId: 'op' }, proof)
      const received = await receive()
      expect(received).toMatchObject({
        version: item.version + 1,
        handledAt: null,
        receivedAt: expect.any(Number)
      })
      expect(await receive()).toEqual(received)
      const action = workerReportContext(local, {
        kind: 'handled',
        scope,
        eventId: item.eventId,
        actionRef: 'accepted'
      })
      await expect(invoke('resolve', { ...change, actionRef: 'accepted' }, action)).rejects.toThrow(
        /version/
      )
      await invoke(
        'resolve',
        { ...change, version: item.version + 1, actionRef: 'accepted' },
        action
      )
      expect(
        await invoke('pending', {}, workerReportContext(local, { kind: 'pending', scope }))
      ).toEqual({ items: [], nextCursor: null })
    } finally {
      client.dispose()
      closeBotsDbStores()
      db.close()
      rmSync(dir, { recursive: true, force: true })
    }
  })
  it('does not accept a transport caller as the host or parse a caller-supplied scope', () => {
    const ctx: RpcContext = { runtime, caller: { kind: 'desktop' } }
    expect(() => invoke('pending', {}, ctx)).toThrow(/host evidence/)
    expect(() =>
      invoke(
        'pending',
        { scope: { host: true } },
        workerReportContext(runtime, { kind: 'pending', scope })
      )
    ).toThrow(/scope/)
    expect(() => invoke('escalate', event, ctx)).toThrow(/host evidence/)
  })
  it('binds host evidence to the original action, operation and event', () => {
    const receipt = workerReportContext(runtime, {
      kind: 'consumed',
      scope,
      sessionId: 'owner',
      eventId: 'report',
      operationId: 'op'
    })
    const action = workerReportContext(runtime, {
      kind: 'handled',
      scope,
      eventId: 'report',
      actionRef: 'action'
    })
    expect(() => invoke('receive', { ...event, operationId: 'other' }, receipt)).toThrow(
      /host evidence/
    )
    expect(() => invoke('receive', { ...event, operationId: 'op' }, { ...receipt })).toThrow(
      /host evidence/
    )
    expect(() => invoke('resolve', { ...event, actionRef: 'other' }, action)).toThrow(
      /host evidence/
    )
    expect(() => invoke('escalate', event, action)).toThrow(/host evidence/)
    const notified = workerReportContext(runtime, { kind: 'ownerNotified', eventId: 'other' })
    expect(() => invoke('escalate', event, notified)).toThrow(/host evidence/)
  })
})
