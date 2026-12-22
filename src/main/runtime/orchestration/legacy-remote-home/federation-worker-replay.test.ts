import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { ORCHESTRATION_FEDERATION_LIFECYCLE_SETTLEMENT_RUNTIME_CAPABILITY } from '../../../../shared/orchestration/orchestration-runtime-capabilities'
import { FederationAckParams } from '../../../../shared/rpc-contract/orchestration/orchestration-federation-relay-params'
import { OrchestrationDb } from '../db/orchestration-db'
import type { FederationRuntime } from '../federation/federation-runtime'
import { reportFailedWorkerStart } from '../workers/turn-stops/failed-worker-start-report'
import { syncFederatedDispatch } from './federation-sync'

const server = { environmentId: 'env_peer', name: 'peer', peerFingerprint: 'fp' }
let directory: string
let home: OrchestrationDb
let remote: OrchestrationDb
let taskId: string
let runId: string
let dispatchId: string

function start(retryOf?: string): string {
  return home.createStartingWorkerDispatch({
    creator: { kind: 'system' },
    maxDepth: 10,
    taskId,
    retryOf,
    startOptions: { agent: 'codex' },
    federation: { ...server, environmentName: server.name, protocolVersion: 3 }
  }).dispatch.id
}

beforeEach(() => {
  directory = mkdtempSync(join(tmpdir(), 'relay-'))
  home = new OrchestrationDb(join(directory, 'home.db'))
  remote = new OrchestrationDb(':memory:')
  runId = home.createRun({
    objective: 'work',
    coordinatorHandle: 'term_coord',
    coordinatorPaneKey: null
  }).id
  taskId = home.createTask({ runId, spec: 'work' }).id
  dispatchId = start()
})

afterEach(() => {
  home.close()
  remote.close()
  rmSync(directory, { recursive: true, force: true })
})

it('rejects a late success after cancellation and keeps the verdict on replay', () => {
  home.reconcileFederatedWorkerStart({ dispatchId, state: 'ready', stage: 'input_accepted' })
  home.beginWorkerStop(dispatchId, 'home')
  home.reconcileFederatedWorkerStop(dispatchId)
  const replacement = start(dispatchId)
  const launch = vi.spyOn(home, 'createStartingWorkerDispatch')
  const report = {
    dispatchId,
    sequence: 1,
    message: {
      id: 'late-success',
      runId,
      from: `dispatch:${dispatchId}`,
      to: `run:${runId}`,
      type: 'worker_done',
      priority: 'normal',
      subject: 'Finished',
      body: 'result',
      payload: JSON.stringify({ dispatchId, taskId, outcome: 'succeeded' })
    },
    lifecycle: { kind: 'worker_report', taskId, outcome: 'succeeded', result: '{}' }
  } as const
  const original = home.importFederatedRelayItem(report)
  expect(original.lifecycle).toMatchObject({ action: 'rejected', code: 'inactive_dispatch' })
  expect(home.importFederatedRelayItem(report).lifecycle).toEqual(original.lifecycle)
  expect(() =>
    home.importFederatedRelayItem({
      ...report,
      message: {
        ...report.message,
        payload: JSON.stringify({ dispatchId, taskId, outcome: 'failed' })
      },
      lifecycle: { ...report.lifecycle, outcome: 'failed' }
    })
  ).toThrowError(expect.objectContaining({ code: 'request_mismatch' }))
  expect(() => home.importFederatedRelayItem({ ...report, sequence: 2 })).toThrowError(
    expect.objectContaining({ code: 'request_mismatch' })
  )
  expect(() =>
    home.importFederatedRelayItem({
      ...report,
      dispatchId: replacement,
      message: { ...report.message, from: `dispatch:${replacement}` }
    })
  ).toThrowError(expect.objectContaining({ code: 'request_mismatch' }))
  expect(home.getFederatedDispatch(replacement)?.to_home_imported_sequence).toBe(0)
  expect(home.getFederatedDispatch(dispatchId)?.to_home_imported_sequence).toBe(1)
  const second = { ...report, sequence: 2, message: { ...report.message, id: 'another-success' } }
  expect(home.importFederatedRelayItem(second).lifecycle).toEqual(original.lifecycle)
  expect(() => home.importFederatedRelayItem({ ...report, sequence: 2 })).toThrowError(
    expect.objectContaining({ code: 'request_mismatch' })
  )
  // A home upgraded with outstanding reports already has the sender but no relay sequence.
  home.db
    .prepare(
      `UPDATE message_dispatch_provenance
          SET sender_snapshot = json_remove(sender_snapshot, '$.relaySequence') WHERE message_id = ?`
    )
    .run(report.message.id)
  expect(home.importFederatedRelayItem(report).lifecycle).toEqual(original.lifecycle)
  expect(home.getWorkerDispatch(dispatchId)?.state).toBe('stopped')
  expect(home.getWorkerDispatch(replacement)?.state).toBe('starting')
  expect(home.getTask(taskId)?.status).toBe('dispatched')
  expect(home.getAllMessagesForHandle(`run:${runId}`).map((mail) => mail.id)).toEqual([
    'another-success',
    'late-success'
  ])
  expect(launch).not.toHaveBeenCalled()
})

it('replays the original failed verdict after a lost ACK, Home restart and explicit retry', async () => {
  home.reconcileFederatedWorkerStart({ dispatchId, state: 'ready', stage: 'input_accepted' })
  remote.createRemoteDispatchAttachment({
    runId,
    dispatchId,
    taskId,
    homePeerFingerprint: 'home',
    protocolVersion: 3,
    runtimeEpoch: 'epoch',
    mutationReceipt: {
      callerFingerprint: 'home',
      requestId: 'attach',
      method: 'orchestration.federationAttachStart',
      payloadHash: 'attach'
    }
  })
  remote.recordRemoteAttachmentStage({ dispatchId, state: 'ready', stage: 'input_accepted' })
  const report = remote.enqueueFederationRelay({
    dispatchId,
    direction: 'to_home',
    kind: 'worker_done',
    payload: JSON.stringify({
      type: 'worker_done',
      subject: 'failed',
      body: 'result',
      payload: JSON.stringify({ dispatchId, taskId, outcome: 'failed' })
    })
  })
  const calls: string[] = []
  let connected = false
  let loseAck = true
  let loseReceipt = true
  const runtime = (): FederationRuntime => ({
    getOrchestrationDb: () => home,
    resolveOrchestrationWorkerServer: async () => server,
    notifyMessageArrived: vi.fn(),
    reconcileLegacyWorkerTerminals: vi.fn(),
    syncOrchestrationFederatedDispatch: vi.fn(),
    callOrchestrationWorkerServer: async (_, method, params) => {
      calls.push(method)
      if (!connected) {
        throw new Error('disconnected')
      }
      if (method === 'status.get') {
        return {
          runtimeId: 'epoch',
          capabilities: [ORCHESTRATION_FEDERATION_LIFECYCLE_SETTLEMENT_RUNTIME_CAPABILITY]
        }
      }
      if (method === 'orchestration.federationPull') {
        expect(params).toMatchObject({ dispatchId, replayUnacknowledged: true })
        return {
          runtimeEpoch: 'epoch',
          items: remote.listPendingFederationRelay(dispatchId, 'to_home')
        }
      }
      if (method !== 'orchestration.federationAck') {
        throw new Error(method)
      }
      const ack = FederationAckParams.parse(params)
      expect(ack.dispatchId).toBe(dispatchId)
      expect(ack.throughSequence).toBe(report.sequence)
      if (remote.hasPendingFederatedWorkerReport(dispatchId)) {
        expect(ack.settlements).toEqual([
          { sequence: report.sequence, lifecycle: { action: 'failed', authority: 'run_home' } }
        ])
      } else {
        expect(ack.settlements).toBeUndefined()
      }
      if (loseAck) {
        throw new Error('lost ACK')
      }
      remote.acknowledgeFederationRelay({
        dispatchId,
        direction: 'to_home',
        throughSequence: ack.throughSequence,
        settleRemoteReports: ack.settlements?.map(({ sequence }) => ({
          sequence,
          outcome: 'failed' as const
        }))
      })
      if (loseReceipt) {
        throw new Error('lost ACK response')
      }
      return { acknowledgedThrough: ack.throughSequence }
    }
  })
  await expect(syncFederatedDispatch(runtime(), dispatchId)).rejects.toThrow('disconnected')
  expect(home.getWorkerDispatch(dispatchId)?.state).toBe('ready')
  connected = true
  await expect(syncFederatedDispatch(runtime(), dispatchId)).rejects.toThrow('lost ACK')
  expect(home.getWorkerDispatch(dispatchId)?.state).toBe('failed')
  expect(home.findNextTerminalFederatedDispatchPendingAcknowledgment(0)?.dispatchId).toBe(
    dispatchId
  )
  expect(remote.hasPendingFederatedWorkerReport(dispatchId)).toBe(true)
  home.close()
  home = new OrchestrationDb(join(directory, 'home.db'))
  const replacement = start(dispatchId)
  const launch = vi.spyOn(home, 'createStartingWorkerDispatch')
  loseAck = false
  await expect(syncFederatedDispatch(runtime(), dispatchId)).rejects.toThrow('lost ACK response')
  expect(remote.hasPendingFederatedWorkerReport(dispatchId)).toBe(false)
  expect(home.findNextTerminalFederatedDispatchPendingAcknowledgment(0)?.dispatchId).toBe(
    dispatchId
  )
  loseReceipt = false
  await expect(syncFederatedDispatch(runtime(), dispatchId)).resolves.toMatchObject({ imported: 0 })
  expect(launch).not.toHaveBeenCalled()
  expect(home.getWorkerDispatch(replacement)?.state).toBe('starting')
  expect(home.getTask(taskId)?.status).toBe('dispatched')
  expect(home.getAllMessagesForHandle(`run:${runId}`).map((mail) => mail.id)).toEqual([
    report.message_id
  ])
  expect(remote.getRemoteDispatchAttachment(dispatchId)?.state).toBe('failed')
  expect(remote.hasPendingFederatedWorkerReport(dispatchId)).toBe(false)
  expect(home.findNextTerminalFederatedDispatchPendingAcknowledgment(0)).toBeUndefined()
  expect(calls).not.toContain('orchestration.federationAttachStart')
})

it('reports a refused start once without offering output or launching a replacement', () => {
  const launch = vi.spyOn(home, 'createStartingWorkerDispatch')
  const worker = home.failWorkerStart(dispatchId, 'remote_attach', 'agent_unconfigured')
  const notify = vi.fn()
  reportFailedWorkerStart(home, worker, notify)
  reportFailedWorkerStart(home, worker, notify)
  const messages = home.getAllMessagesForHandle(`run:${runId}`)
  expect(messages).toHaveLength(1)
  expect(messages[0].body).toContain('agent_unconfigured')
  expect(messages[0].body).not.toContain('worker-read')
  expect(home.getWorkerDispatch(dispatchId)?.state).toBe('failed')
  expect(launch).not.toHaveBeenCalled()
})
