import { afterEach, describe, expect, it, vi } from 'vitest'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { inProcessBotsDbWorkerClient } from '../../../../bots/bot-work-worker.test-fixture'
import { closeBotsDbStores } from '../../../../bots/db-worker/bots-db-worker-entry'
import {
  persistTurnFailure,
  recoverWorkerReports,
  startWorkerReportRecovery
} from '../../worker-reports/recovery'
import { workerReportClient } from '../../worker-reports/report-client'
import { agentSessionFailureFact } from '../../../../../shared/agent-session/failures/agent-session-failure'
import { agentSessionFailureWords } from '../../../../../shared/agent-session/failures/agent-session-failure-words'
import { testOrcaSessionId } from '../../../../../shared/agent-session/identity/orca-session-address-test-fixture'
import { OPENCODE_ACP_DIALECT } from '../../../../acp/acp-dialects/opencode-dialect'
import { acpPromptRejection } from '../../../../acp/turns/acp-prompt-failure'
import { piRpcRetryFailure } from '../../../../pi/rpc/rpc-retry-activity'
import { ClaudeAssistantFailures } from '../../../../claude/structured/journal/claude-assistant-failures'
import { CodexTurnFailures } from '../../../../codex/structured/journal/codex-turn-failures'
import { CODEX_JOURNAL_ADMITTED } from '../../../../codex/structured/journal/codex-structured-journal-contracts'
import type { AgentSessionFailureFact } from '../../../../../shared/agent-session/failures/agent-session-failure'
import { AcpStructuredLane } from '../../../../acp/journal/acp-structured-lane'
import { deferred } from '../../../../acp/process/testing/acp-scripted-agent.test-support'
import { providerTimelineSink } from '../../../../native-chat/agent-session-timeline/provider-timeline-plan'
import { setStructuredAgentSessionHost } from '../../../../native-chat/agent-session-wire/host/structured-agent-session-registry'
import { recordingStructuredAgentSessionLogger } from '../../../../native-chat/agent-session-wire/host/testing/structured-agent-session-logger.test-fixture'
import {
  HOST_TEST_LOCATION,
  HOST_TEST_NOW as NOW
} from '../../../../native-chat/agent-session-wire/host/testing/structured-agent-session-host-test-data.test-fixture'
import { eventually } from '../../../../native-chat/agent-session-wire/host/testing/structured-agent-session-queued-message-rig-provider.test-fixture'
import {
  createQueuedMessageTestRig,
  type QueuedMessageTestRig
} from '../../../../native-chat/agent-session-wire/host/testing/structured-agent-session-queued-message-rig.test-fixture'
import type { StructuredAgentSessionRequestFailure } from '../../../../native-chat/agent-session-wire/observations/structured-agent-session-request-failures'
import { OrchestrationDb } from '../../db/orchestration-db'
import { readWorkerPresence } from '../../db/worker-presence/worker-presence-store'
import { parseFederatedLifecycle } from '../../legacy-remote-home/federation-sync-message'
import {
  mintStructuredWorkerHandle,
  mintStructuredWorkerPaneKey,
  structuredWorkerIdentities,
  structuredWorkerProcessIncarnation
} from '../../terminal-authority/structured-sessions/structured-worker-identity'
import { escalateChatWorkerError } from './chat-worker-error-escalation'
import { observeChatWorkerWorking } from './chat-worker-turn-stops'
import { observeWorker } from './worker-presence-report'
import {
  endsWorkerAttempt,
  replayWorkerTurnFailure,
  type WorkerTurnFailureObservation,
  settleFailedWorkerTurn,
  turnFailureReportId
} from './worker-turn-failure-settlement'

const SESSION = testOrcaSessionId('7e3b9d15-2c4a-4f86-a0b1-5c9e2d7f3b64')
const HANDLE = mintStructuredWorkerHandle()
const PANE = mintStructuredWorkerPaneKey(SESSION)
const HOST = { kind: 'local', hostId: 'local' } as const
const FAILURE = {
  from: HANDLE,
  turnKey: 'proc-1:1000',
  requestError: {
    text: 'Provider closed before reply finished.',
    kind: 'providerResponseFailed',
    facts: { failureKind: 'providerResponseFailed', requestId: 'turn-1' }
  }
}

let db: OrchestrationDb | undefined
let rig: QueuedMessageTestRig | undefined
let lane: AcpStructuredLane | undefined

afterEach(async () => {
  lane?.dispose()
  structuredWorkerIdentities.forget(HANDLE)
  setStructuredAgentSessionHost(null)
  await rig?.dispose()
  db?.close()
  lane = rig = db = undefined
})

function seed(paired = false, stage: 'ready' | 'stopping' = 'ready', path = ':memory:') {
  const d = (db = new OrchestrationDb(path))
  const run = d.createRun({
    objective: 'review',
    coordinatorHandle: 'coord',
    coordinatorPaneKey: null
  })
  const task = d.createTask({ spec: 'review diff', runId: run.id })
  const id = paired
    ? 'dsp_remote'
    : d.createStartingWorkerDispatch({
        creator: { kind: 'system' },
        maxDepth: 10,
        taskId: task.id,
        startOptions: {}
      }).dispatch.id
  const inc = structuredWorkerProcessIncarnation(SESSION)
  const auth = {
    dispatchId: id,
    paneKey: PANE,
    processIncarnation: inc,
    worktreeId: HOST_TEST_LOCATION.workspaceId,
    effects: [],
    setupState: 'not_applicable' as const
  }
  if (paired) {
    const receipt = { callerFingerprint: 'p', requestId: 'r1', method: 'attach', payloadHash: 'h' }
    d.createRemoteDispatchAttachment({
      dispatchId: id,
      taskId: task.id,
      homePeerFingerprint: 'p',
      protocolVersion: 99,
      runtimeEpoch: 'e1',
      mutationReceipt: receipt
    })
    d.prepareRemoteAttachmentAuthority({ ...auth, terminalHandle: HANDLE })
    d.recordRemoteAttachmentStage({
      dispatchId: id,
      stage,
      state: stage === 'ready' ? 'ready' : 'stop_unknown'
    })
    structuredWorkerIdentities.register({
      handle: HANDLE,
      sessionId: SESSION,
      agent: 'codex',
      paneKey: PANE,
      processIncarnation: inc,
      worktreeId: auth.worktreeId,
      hostScope: HOST
    })
  } else {
    d.prepareStartingWorkerAuthority({
      ...auth,
      handle: HANDLE,
      hostScope: JSON.stringify(HOST),
      terminalOwnership: 'created'
    })
    d.markWorkerDispatchReady(id)
  }
  const woken: [string, string, string | undefined][] = []
  const retire = vi.fn<() => Promise<void>>().mockResolvedValue(undefined)
  const deps = {
    persistTurnFailure: vi
      .fn<
        (db: OrchestrationDb, fact: WorkerTurnFailureObservation) => Promise<() => Promise<void>>
      >()
      .mockResolvedValue(retire),
    getDb: () => d,
    notify: (h: string, t: string, m?: string) => void woken.push([h, t, m]),
    isWaitingForMail: () => false
  }
  const cur = () => d.getDispatchContextById(id)!
  const target = () =>
    paired
      ? ({ kind: 'remote', attachment: d.getRemoteDispatchAttachment(id)! } as const)
      : ({ kind: 'local', dispatch: cur() } as const)
  const relayed = () =>
    d.listFederationRelay({ dispatchId: id, direction: 'to_home', afterSequence: 0 })
  const settle = () => settleFailedWorkerTurn(d, target(), FAILURE, deps)
  const totalChanges = () => d.db.prepare('SELECT total_changes() AS n').get()
  return { d, run, task, id, deps, retire, woken, cur, target, relayed, settle, totalChanges }
}

async function startChat(
  paired = false,
  wrap?: (f: StructuredAgentSessionRequestFailure) => StructuredAgentSessionRequestFailure,
  path?: string
) {
  const base = seed(paired, 'ready', path)
  const reports: Promise<void>[] = []
  rig = await createQueuedMessageTestRig({
    sessionId: SESSION,
    restartable: true,
    hostDeps: {
      onRequestFailure: (f) => void reports.push(escalateChatWorkerError(wrap?.(f) ?? f, base.deps))
    }
  })
  setStructuredAgentSessionHost(rig.host)
  await rig.store.setSessionTabVisibility(SESSION, true)
  const { sessions } = rig.host.collaboratorsForTests()
  await eventually(() => expect(sessions.get(SESSION)?.child?.phase).toBe('ready'))
  const child = sessions.get(SESSION)?.child
  const sink = providerTimelineSink(rig.providerEvents())
  if (!child?.generation || !sink) {
    throw new Error('expected attached provider')
  }
  lane = new AcpStructuredLane({
    sink,
    sessionId: SESSION,
    agent: 'codex',
    agentName: 'Worker',
    generation: child.generation,
    providerSessionId: 'fixture-thread',
    dialect: OPENCODE_ACP_DIALECT,
    logger: recordingStructuredAgentSessionLogger().logger,
    onInputAccepted: () => {},
    onFailed: (r) => {
      throw new Error(r)
    }
  })
  lane.apply([{ type: 'turn.open', turn: 'work', at: NOW - 100 }])
  await sink.written?.()
  const failTurn = async (
    kind: 'providerResponseFailed' | 'providerUnavailable' | AgentSessionFailureFact,
    turn = 'work'
  ) => {
    const words = agentSessionFailureWords(
      typeof kind === 'string' ? agentSessionFailureFact(kind) : kind,
      { surface: 'row' }
    )
    lane!.apply([
      ...(turn === 'work' ? [] : [{ type: 'turn.open' as const, turn, at: NOW }]),
      { type: 'item.open', item: `f-${turn}`, join: { turn }, body: { kind: 'status', ...words } },
      { type: 'turn.end', turn, state: 'completed', outcome: 'failure', at: NOW }
    ])
    await sink.written?.()
  }
  const mail = async () => {
    await new Promise<void>((r) => setImmediate(r))
    await Promise.all(reports)
    return base.d
      .getUnreadRunMailbox(base.run.id, 20, ['escalation'])
      .map((m) => JSON.parse(m.payload ?? 'null'))
  }
  return { ...base, sink, reports, failTurn, mail }
}

describe('settleFailedWorkerTurn', () => {
  it.each(['unchanged', 'next turn', 'new generation', 'journal only', 'rebound'])(
    'replays only a current failure after restart with %s',
    async (race) => {
      const dir = mkdtempSync(join(tmpdir(), 'failed-observation-'))
      const path = join(dir, 'work.sqlite')
      const client = inProcessBotsDbWorkerClient()
      try {
        const w = await startChat(false, undefined, path)
        const starts = rig!.starts.mock.calls.length
        const host = {
          workerReports: workerReportClient(client),
          getWorkerTurnStopReportDeps: () => ({ ...w.deps, getDb: () => db ?? null }),
          notifyMessageArrived: (handle: string) => w.deps.notify(handle, 'escalation')
        }
        startWorkerReportRecovery(host, w.d, () => db === w.d)
        w.deps.persistTurnFailure.mockImplementation(persistTurnFailure)
        vi.spyOn(w.d, 'insertMessage').mockImplementationOnce(() => {
          throw new Error('mail unavailable')
        })
        await w.failTurn('providerResponseFailed')
        expect(await w.mail()).toEqual([])
        w.d.close()
        closeBotsDbStores()
        db = new OrchestrationDb(path)
        const reopened = db
        const recover = () => recoverWorkerReports(host, reopened, () => db === reopened)
        if (race !== 'unchanged') {
          const history = rig!.host.history
          vi.spyOn(rig!.host, 'history').mockImplementationOnce(async (input) => {
            const snapshot = await history(input)
            if (race === 'rebound') {
              reopened.db
                .prepare("UPDATE dispatch_contexts SET process_incarnation='different' WHERE id=?")
                .run(w.id)
              return snapshot
            }
            if (race !== 'new generation') {
              lane!.apply([{ type: 'turn.open', turn: 'next', at: NOW }])
              await w.sink.written?.()
            }
            if (race !== 'journal only') {
              observeChatWorkerWorking(SESSION, host.getWorkerTurnStopReportDeps())
              expect(readWorkerPresence(reopened, w.id)?.generation).toBe(1)
            }
            return snapshot
          })
          await recover()
          await recover()
          expect(reopened.getDispatchContextById(w.id)?.status).toBe('dispatched')
          expect(reopened.getUnreadRunMailbox(w.run.id, 20, ['escalation'])).toEqual([])
          expect(rig!.starts).toHaveBeenCalledTimes(starts)
          return
        }
        await recover()
        await recover()
        expect(reopened.getDispatchContextById(w.id)?.status).toBe('failed')
        expect(reopened.getUnreadRunMailbox(w.run.id, 20, ['escalation'])).toHaveLength(1)
        expect(
          await host.workerReports(reopened, {
            kind: 'scan',
            lease: 'restart',
            now: Number.MAX_SAFE_INTEGER
          })
        ).toEqual([])
        expect(rig!.starts).toHaveBeenCalledTimes(starts)
      } finally {
        client.dispose()
        closeBotsDbStores()
        db?.close()
        db = undefined
        rmSync(dir, { recursive: true, force: true })
      }
    }
  )
  it('recovers the same attempt after the failure mail transaction rolls back', async () => {
    const w = await startChat()
    const starts = rig!.starts.mock.calls.length
    vi.spyOn(w.d, 'insertMessage').mockImplementationOnce(() => {
      throw new Error('disk full')
    })
    await w.failTurn('providerResponseFailed')
    expect(await w.mail()).toEqual([])
    expect(w.cur().status).toBe('dispatched')
    expect(w.deps.persistTurnFailure).toHaveBeenCalledOnce()
    const observation = w.deps.persistTurnFailure.mock.calls[0]![1]
    const runtime = { getWorkerTurnStopReportDeps: () => w.deps }
    expect(w.retire).not.toHaveBeenCalled()
    vi.spyOn(w.d, 'hasOpenHelperDispatch').mockReturnValueOnce(true)
    expect(await replayWorkerTurnFailure(w.d, observation, runtime)).toBe('failed')
    expect(w.cur().status).toBe('dispatched')
    expect(await replayWorkerTurnFailure(w.d, observation, runtime)).toBe('settled')
    expect(await replayWorkerTurnFailure(w.d, observation, runtime)).toBe('settled')
    expect(await w.mail()).toMatchObject([{ outcome: 'failed', requestId: observation.requestId }])
    expect(w.cur().status).toBe('failed')
    expect(w.woken).toHaveLength(1)
    expect(rig!.starts).toHaveBeenCalledTimes(starts)
  })

  it('keeps the worker running when a new turn supersedes an uncommitted failure', async () => {
    const w = await startChat()
    const starts = rig!.starts.mock.calls.length
    vi.spyOn(w.d, 'insertMessage').mockImplementationOnce(() => {
      throw new Error('disk full')
    })
    await w.failTurn('providerResponseFailed')
    await w.mail()
    lane!.apply([{ type: 'turn.open', turn: 'new', at: NOW }])
    await w.sink.written?.()
    const observation = w.deps.persistTurnFailure.mock.calls[0]![1]
    const runtime = { getWorkerTurnStopReportDeps: () => w.deps }
    expect(await replayWorkerTurnFailure(w.d, observation, runtime)).toBe('refused')
    expect(w.cur().status).toBe('dispatched')
    expect(w.woken).toEqual([])
    expect(rig!.starts).toHaveBeenCalledTimes(starts)
  })

  it.each([
    ['opencode', 'providerRejected'],
    ['claude', 'notSignedIn'],
    ['codex', 'providerUnavailable'],
    ['pi', 'providerResponseFailed']
  ] as const)(
    'relays %s blocked or exhausted turns only after retries end',
    async (agent, expected) => {
      const w = await startChat(true, (request) => ({ ...request, agent }))
      const starts = rig!.starts.mock.calls.length
      const retry = agentSessionFailureWords(agentSessionFailureFact('providerRetrying'), {
        surface: 'row'
      })
      lane!.apply([
        {
          type: 'item.open',
          item: 'retry',
          join: { turn: 'work' },
          body: { kind: 'status', ...retry }
        }
      ])
      await w.sink.written?.()
      await w.mail()
      expect(w.relayed()).toEqual([])
      expect(w.d.getRemoteDispatchAttachment(w.id)?.state).toBe('ready')
      let failure: AgentSessionFailureFact | undefined
      if (agent === 'opencode') {
        failure = acpPromptRejection('prompt refused', false, undefined, undefined)
      } else if (agent === 'claude') {
        const claude = new ClaudeAssistantFailures()
        claude.authRetry(
          { type: 'system', subtype: 'api_retry', error_status: 401, attempt: 10 },
          'work'
        )
        failure = claude.takeAuthFailure('work')?.row.failure
      } else if (agent === 'codex') {
        const codex = new CodexTurnFailures({
          activeTurn: () => 'work',
          append: (_thread, _payload, frame) => {
            failure = frame.body.failure
            return CODEX_JOURNAL_ADMITTED
          }
        })
        const frame = {
          threadId: 't',
          turnId: 'work',
          willRetry: false,
          error: {
            message: 'Too many requests',
            codexErrorInfo: { responseTooManyFailedAttempts: { httpStatusCode: 429 } }
          }
        }
        codex.appendTerminal('notification:error', frame, frame, 't')
      } else {
        failure = piRpcRetryFailure({ type: 'auto_retry_end', success: false })
      }
      expect(failure?.kind).toBe(expected)
      const kinds = [
        'notSignedIn',
        'providerUnavailable',
        'usageLimitReached',
        'providerResponseFailed'
      ] as const
      const turns = kinds.map((kind) =>
        kind === expected ? failure! : agentSessionFailureFact(kind)
      )
      if (expected === 'providerRejected') {
        turns.unshift(failure!)
      }
      for (const [index, fact] of turns.entries()) {
        await w.failTurn(fact, index === 0 ? 'work' : `work-${index}`)
        await w.mail()
        const rows = w.relayed()
        expect(rows).toHaveLength(index + 1)
        const terminal = fact.kind === 'providerResponseFailed'
        expect(rows[index]!.kind).toBe(terminal ? 'worker_done' : 'escalation')
        const payload = JSON.parse(JSON.parse(rows[index]!.payload).payload)
        expect(payload).toMatchObject({ dispatchId: w.id, agent, failureKind: fact.kind })
        expect(payload.outcome).toBe(terminal ? 'failed' : undefined)
        if (!terminal) {
          expect(w.d.getRemoteDispatchAttachment(w.id)?.state).toBe('ready')
        }
      }
      expect(w.retire).toHaveBeenCalledOnce()
      expect(rig!.starts).toHaveBeenCalledTimes(starts)
    }
  )
  it('settles local & paired failures idempotently with dock facts, wake id, and refusal guards', () => {
    expect(endsWorkerAttempt({ kind: 'providerResponseFailed' })).toBe(true)
    for (const kind of ['usageLimitReached', 'providerUnavailable', 'cancelled', undefined]) {
      expect(endsWorkerAttempt({ kind })).toBe(false)
    }
    const replayZeroWrites = (w: ReturnType<typeof seed>) => {
      const writes = w.totalChanges()
      const exec = vi.spyOn(w.d.db, 'exec')
      for (let i = 0; i < 100; i++) {
        expect(w.settle()).toBe('settled')
      }
      expect(w.totalChanges()).toEqual(writes)
      expect(exec).not.toHaveBeenCalled()
    }
    const w = seed()
    observeWorker(w.d, w.target(), { presence: 'working' }, w.deps)
    const before = readWorkerPresence(w.d, w.id)
    expect(w.settle()).toBe('settled')
    expect([
      w.cur().status,
      w.d.getWorkerDispatch(w.id)?.state,
      w.d.getTask(w.task.id)?.status
    ]).toEqual(['failed', 'failed', 'failed'])
    expect(readWorkerPresence(w.d, w.id)).toEqual(before)
    const msg = w.d.getMessageById(turnFailureReportId(w.id, FAILURE.turnKey))!
    expect(msg.body).toContain('Its Dispatch is closed as failed.')
    expect(w.woken).toEqual([[msg.to_handle, 'escalation', msg.id]])
    expect(JSON.parse(w.cur().last_failure!).completedAt).toBe(JSON.parse(msg.payload!).failedAt)
    expect(
      w.d.db
        .prepare('SELECT report_id, reason FROM worker_dock_facts WHERE dispatch_id = ?')
        .get(w.id)
    ).toEqual({ report_id: msg.id, reason: msg.body.slice(0, 512) })
    replayZeroWrites(w)
    w.d.close()

    const p = seed(true, 'ready')
    expect(p.settle()).toBe('settled')
    replayZeroWrites(p)
    const [relayed] = p.relayed()
    expect(relayed).toMatchObject({
      kind: 'worker_done',
      message_id: turnFailureReportId('dsp_remote', FAILURE.turnKey)
    })
    expect(
      parseFederatedLifecycle(
        JSON.parse(relayed!.payload),
        relayed!.message_id,
        'dsp_remote',
        p.task.id
      )
    ).toMatchObject({ kind: 'worker_report', outcome: 'failed' })
    p.d.close()

    const check = (mutate: (x: ReturnType<typeof seed>) => void, want: string) => {
      const s = seed()
      mutate(s)
      expect(s.settle()).toBe(want)
      s.d.close()
    }
    check(
      (x) =>
        x.d.db
          .prepare("UPDATE worker_dispatches SET state = 'stopping' WHERE dispatch_id = ?")
          .run(x.id),
      'refused'
    )
    check((x) => void vi.spyOn(x.d, 'hasOpenHelperDispatch').mockReturnValue(true), 'refused')
    check((x) => {
      vi.spyOn(console, 'warn').mockImplementation(() => {})
      vi.spyOn(x.d, 'insertMessage').mockImplementation(() => {
        throw new Error('disk full')
      })
    }, 'failed')
    const rStop = seed(true, 'stopping')
    expect([rStop.settle(), rStop.relayed()]).toEqual(['refused', []])
  })

  it.each([false, true])(
    'skips superseded chat failures and settles current ones end to end (paired: %s)',
    async (paired) => {
      const reading = deferred<void>()
      const resume = deferred<void>()
      let hold = true
      const w = await startChat(paired, (f) => {
        if (!hold) {
          return f
        }
        hold = false
        return {
          ...f,
          read: async () => {
            const snap = await f.read()
            reading.resolve(undefined)
            await resume.promise
            return snap
          }
        }
      })
      observeChatWorkerWorking(SESSION, w.deps)
      try {
        await w.failTurn('providerResponseFailed')
        await reading.promise
        if (paired) {
          lane!.apply([{ type: 'turn.open', turn: 'next', at: NOW }])
          await w.sink.written?.()
        } else {
          await w.failTurn('providerUnavailable', 'next')
          await w.reports[1]
          expect(readWorkerPresence(w.d, w.id)?.fence).toMatch(/^request:/)
        }
      } finally {
        resume.resolve(undefined)
      }
      const before = await w.mail()
      if (paired) {
        expect(w.relayed()).toEqual([])
      } else {
        expect(before).toMatchObject([{ failureKind: 'providerUnavailable' }])
        expect(w.cur().status).toBe('dispatched')
      }
      if (!paired) {
        const fenceBefore = readWorkerPresence(w.d, w.id)?.fence
        const failInsert = vi.spyOn(w.d, 'insertMessage').mockImplementationOnce(() => {
          throw Object.assign(new Error('disk full'), { code: 'ERR_SQLITE_ERROR', errcode: 13 })
        })
        vi.spyOn(console, 'warn').mockImplementation(() => {})
        await w.failTurn('providerResponseFailed', 'disk-err')
        expect(await w.mail()).toHaveLength(before.length)
        expect([w.cur().status, readWorkerPresence(w.d, w.id)?.fence]).toEqual([
          'dispatched',
          fenceBefore
        ])
        failInsert.mockRestore()
      }
      await w.failTurn('providerResponseFailed', 'final')
      const after = await w.mail()
      if (paired) {
        expect(w.relayed()).toMatchObject([{ kind: 'worker_done' }])
      } else {
        expect(after.at(-1)).toMatchObject({
          dispatchId: w.id,
          failureKind: 'providerResponseFailed',
          outcome: 'failed'
        })
        expect([w.cur().status, w.d.getTask(w.task.id)?.status]).toEqual(['failed', 'failed'])
      }
    }
  )
})
