import type { StructuredAgentSessionRequestFailure } from '../../../../native-chat/agent-session-wire/observations/structured-agent-session-request-failures'
import { clearedInto } from '../../addressing/session-lineage/structured-session-lineage'
import type { OrchestrationDb } from '../../db/orchestration-db'
import { observeWorker } from './worker-presence-report'
import {
  readStructuredAgentSessionRecord,
  resolveStructuredWorkerIdentityForSession
} from '../../terminal-authority/structured-sessions/structured-worker-authority'
import {
  workerTurnStopDispatchId,
  type WorkerRequestError,
  type WorkerTurnStopDispatch,
  type WorkerTurnStopReportDeps
} from './worker-turn-stop-report'
import {
  endsWorkerAttempt,
  settleFailedWorkerTurn,
  type WorkerTurnFailure,
  type WorkerTurnFailureObservation
} from './worker-turn-failure-settlement'
export function chatWorkerRemoteAttachment(
  sessionId: string,
  db: OrchestrationDb
): { target: WorkerTurnStopDispatch; worker: string } | null {
  const worker = resolveStructuredWorkerIdentityForSession(sessionId, db)
  const attachment = worker?.paneKey && db.findActiveRemoteAttachmentForPane(worker.paneKey)
  return worker && attachment
    ? { target: { kind: 'remote', attachment }, worker: worker.handle }
    : null
}

/** Settles a failed provider turn inside the chat's journal order, only while that turn is still current. */
export async function settleCurrentChatWorkerTurn(
  db: OrchestrationDb,
  request: StructuredAgentSessionRequestFailure,
  failure: WorkerTurnFailure,
  deps: WorkerTurnStopReportDeps,
  currentTarget: () => WorkerTurnStopDispatch | undefined,
  reportRest: (target: WorkerTurnStopDispatch) => void,
  attempt: Pick<WorkerTurnFailureObservation, 'dispatchId' | 'remote' | 'generation'>
): Promise<void> {
  const { sessionId, turn } = request
  if (!turn || turn.superseded.aborted) {
    return
  }
  const observation = {
    ...attempt,
    from: failure.from,
    sessionId,
    requestId: request.id,
    agent: request.agent
  }
  // Never hold the journal lock over storage I/O. Recheck authority after the durable write.
  const retire = await deps.persistTurnFailure?.(db, observation).catch((error: unknown) => {
    console.warn('[orchestration] recording a failed worker turn failed', attempt.dispatchId, error)
    return undefined
  })
  let rolledBack = false
  await turn.runIfCurrent(() => {
    const record = deps.getDb() === db ? readStructuredAgentSessionRecord(sessionId) : null
    const current =
      deps.getDb() === db && !(record && clearedInto(record)) ? currentTarget() : undefined
    if (current) {
      const outcome = settleFailedWorkerTurn(db, current, failure, deps)
      rolledBack = outcome === 'failed'
      if (outcome === 'refused') {
        reportRest(current)
      }
    }
  })
  if (!rolledBack) {
    await retire?.()
  } else if (!retire) {
    await deps.persistTurnFailure?.(db, observation)
  }
}

export async function settleRemoteChatWorkerTurnFailure(
  db: OrchestrationDb,
  request: StructuredAgentSessionRequestFailure,
  remote: { target: WorkerTurnStopDispatch; worker: string },
  requestError: WorkerRequestError,
  deps: WorkerTurnStopReportDeps
): Promise<void> {
  const dispatchId = workerTurnStopDispatchId(remote.target)
  const rest = {
    from: remote.worker,
    reason: 'errored' as const,
    lastOutput: undefined,
    requestError
  }
  const key = `request:${request.kind}:${request.id}`
  const fence = `request:${request.sessionId}:${request.kind}:${request.id}`
  const current = () => {
    const w = chatWorkerRemoteAttachment(request.sessionId, db)
    return w?.worker === remote.worker && workerTurnStopDispatchId(w.target) === dispatchId
      ? w.target
      : undefined
  }
  const report = (target: WorkerTurnStopDispatch) =>
    observeWorker(db, target, { presence: 'at-rest', fence, legacyStopKey: key, rest }, deps)
  if (request.kind === 'turn' && request.outcome === 'failure' && endsWorkerAttempt(requestError)) {
    await settleCurrentChatWorkerTurn(
      db,
      request,
      { turnKey: `${request.sessionId}:${request.id}`, requestError, from: remote.worker },
      deps,
      current,
      report,
      { dispatchId, remote: true, generation: null }
    )
    return
  }
  const reportCurrent = () => {
    const target = deps.getDb() === db && current()
    if (target) {
      report(target)
    }
  }
  if (request.turn) {
    await request.turn.runIfCurrent(reportCurrent)
  } else {
    reportCurrent()
  }
}
