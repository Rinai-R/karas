// A worker turn that ended on a provider failure its own retries could not recover: the attempt is over.
import { ORCHESTRATION_FEDERATION_LIFECYCLE_SETTLEMENT_PROTOCOL_VERSION } from '../../../../../shared/orchestration/orchestration-runtime-capabilities'
import { isOrcaSessionId } from '../../../../../shared/agent-session/identity/orca-session-address'
import { dispatchAssigneeOrcaSessionId } from '../../addressing/session-lineage/dispatch-assignee-orca-session-id'
import { canonicalOrcaSessionId } from '../../addressing/session-lineage/canonical-orca-session-id'
import type { OrcaRuntimeService } from '../../../orca-runtime'
import { withFailedJournalTurn } from './worker-failure-journal'
import { buildChatWorkerRequestError } from './chat-worker-error-words'
import type { OrchestrationDb } from '../../db/orchestration-db'
import { OrchestrationError } from '../../orchestration-error'
import { runLifecycleWriteTransaction } from '../../db/lifecycle-write-transaction-runner'
import {
  encodeTurnFailureResult,
  PROVIDER_TURN_FAILURE_KIND
} from '../../db/dispatch-context/dispatch-worker-result'
import { escalateWorkerFailure } from '../reports/worker-failure-escalation'
import { workerReportObservation } from '../reports/worker-report-observation'
import { dispatchReportMailbox } from '../reports/dispatch-report-mailbox'
import { isWorkerStateIn, SETTLEABLE_WORKER_STATES } from '../reports/worker-report-admission'
import { describeStop } from './worker-turn-stop-wording'
import { hasRelayedWorkerReport } from '../../db/worker-presence/worker-presence-store'
import { stringifyRedactedPayload } from '../../terminal-authority/views/worker-terminal-redaction'
import {
  stopReportId,
  workerTurnStopDispatchId,
  type WorkerRequestError,
  type WorkerTurnStop,
  type WorkerTurnStopDispatch,
  type WorkerTurnStopReportDeps
} from './worker-turn-stop-report'

export type WorkerTurnFailure = { from: string; turnKey: string; requestError: WorkerRequestError }
export type TurnFailureSettlement = 'settled' | 'refused' | 'failed'
export type WorkerTurnFailureObservation = {
  dispatchId: string
  remote: boolean
  generation: number | null
  from: string
  sessionId: string
  requestId: string
  agent: string
}
const SUBJECT = 'Worker failed on an error'
class NotSettled extends Error {}
class SettlementDeferred extends Error {}

export function endsWorkerAttempt(error: Pick<WorkerRequestError, 'kind'>): boolean {
  return error.kind === PROVIDER_TURN_FAILURE_KIND
}

export function turnFailureReportId(dispatchId: string, turnKey: string): string {
  return stopReportId(dispatchId, `turn-failed:${turnKey}`)
}

/** Check the original journal without sending a prompt or starting another worker. */
export async function replayWorkerTurnFailure(
  db: OrchestrationDb,
  observation: WorkerTurnFailureObservation,
  runtime: Pick<OrcaRuntimeService, 'getWorkerTurnStopReportDeps'>
): Promise<TurnFailureSettlement> {
  const { dispatchId, remote, from, requestId, sessionId, agent } = observation
  return withFailedJournalTurn(sessionId, requestId, () => {
    const deps = runtime.getWorkerTurnStopReportDeps()
    if (deps.getDb() !== db) {
      return 'failed'
    }
    const requestError = buildChatWorkerRequestError(
      { sessionId, id: requestId, agent, outcome: 'failure' },
      { kind: PROVIDER_TURN_FAILURE_KIND, text: 'The provider failed to complete this turn.' },
      null
    )
    return settleAttempt(
      db,
      remote,
      dispatchId,
      { from, turnKey: `${sessionId}:${requestId}`, requestError },
      deps,
      observation
    )
  })
}

/** Settles the exact attempt as failed and mails its coordinator in one write, independent of presence. */
export function settleFailedWorkerTurn(
  db: OrchestrationDb,
  target: WorkerTurnStopDispatch,
  failure: WorkerTurnFailure,
  deps: Pick<WorkerTurnStopReportDeps, 'notify' | 'isChatMailbox' | 'coordinatorApprovals'>
): TurnFailureSettlement {
  return settleAttempt(
    db,
    target.kind === 'remote',
    workerTurnStopDispatchId(target),
    failure,
    deps
  )
}

function matchesSession(
  { sessionId, from }: WorkerTurnFailureObservation,
  processIncarnation: string | null
) {
  return (
    isOrcaSessionId(sessionId) &&
    dispatchAssigneeOrcaSessionId({ handle: from, processIncarnation }) ===
      canonicalOrcaSessionId(sessionId)
  )
}

function settleAttempt(
  db: OrchestrationDb,
  remote: boolean,
  dispatchId: string,
  failure: WorkerTurnFailure,
  deps: Pick<WorkerTurnStopReportDeps, 'notify' | 'isChatMailbox' | 'coordinatorApprovals'>,
  replay?: WorkerTurnFailureObservation
): TurnFailureSettlement {
  const id = turnFailureReportId(dispatchId, failure.turnKey)
  const stop: WorkerTurnStop = {
    from: failure.from,
    reason: 'errored',
    lastOutput: undefined,
    requestError: failure.requestError,
    settled: 'failed'
  }
  try {
    const settled = remote
      ? relayRemoteAttempt(db, dispatchId, stop, id, replay)
      : settleLocalAttempt(db, dispatchId, stop, id, deps, replay)
    return settled ? 'settled' : 'refused'
  } catch (error) {
    if (error instanceof SettlementDeferred) {
      return replay ? 'failed' : 'refused'
    }
    if (error instanceof NotSettled) {
      return 'refused'
    }
    console.warn('[orchestration] settling a failed worker turn failed', dispatchId, error)
    return !replay && error instanceof OrchestrationError ? 'refused' : 'failed'
  }
}

function settleLocalAttempt(
  db: OrchestrationDb,
  dispatchId: string,
  stop: WorkerTurnStop,
  id: string,
  deps: Pick<WorkerTurnStopReportDeps, 'notify' | 'isChatMailbox' | 'coordinatorApprovals'>,
  replay?: WorkerTurnFailureObservation
): boolean {
  if (db.getMessageById(id)) {
    return true
  }
  const dispatch = db.getDispatchContextById(dispatchId, replay?.generation)
  if (
    !dispatch ||
    dispatch.assignee_handle !== stop.from ||
    (replay && !matchesSession(replay, dispatch.process_incarnation)) ||
    (dispatch.status !== 'pending' && dispatch.status !== 'dispatched') ||
    db.isWorkerStopRequested(dispatchId)
  ) {
    return false
  }
  if (db.hasOpenHelperDispatch(dispatchId)) {
    throw new SettlementDeferred()
  }
  const woken: [string, string][] = []
  const failedAt = new Date().toISOString()
  runLifecycleWriteTransaction(db.db, 'worker_turn_failure', () => {
    if (db.getMessageById(id)) {
      return
    }
    const owningRun = db.getRun(dispatch.run_id)
    const mailbox = dispatchReportMailbox(db, dispatch)
    const hasRecipient = Boolean(
      owningRun && owningRun.legacy !== 1
        ? mailbox
        : db.getActiveCoordinatorRun()?.coordinator_handle
    )
    const message = escalateWorkerFailure(
      db,
      dispatch,
      {
        id,
        from: stop.from,
        mailbox: () => mailbox,
        describe: (task) => ({
          subject: SUBJECT,
          body: describeStop(stop, {
            task,
            taskId: dispatch.task_id,
            dispatchId,
            chatCoordinator: deps.isChatMailbox?.(mailbox) === true,
            taskReady: false,
            coordinatorApprovals: deps.coordinatorApprovals?.() === true
          })
        }),
        payload: {
          taskId: dispatch.task_id,
          dispatchId,
          handle: stop.from,
          ...stop.requestError?.facts,
          outcome: 'failed',
          failedAt
        }
      },
      (handle, type) => woken.push([handle, type])
    )
    if (!message) {
      throw hasRecipient
        ? new Error('Failed to insert failure escalation')
        : new SettlementDeferred()
    }
    const settlement = db.settleWorkerReportInTransaction({
      taskId: dispatch.task_id,
      dispatchId,
      outcome: 'failed',
      observation: workerReportObservation(message),
      result: encodeTurnFailureResult({
        outcome: 'failed',
        messageId: id,
        reportedBy: stop.from,
        subject: message.subject,
        body: message.body,
        completedBy: stop.from,
        filesModified: [],
        reportPath: null,
        completedAt: failedAt,
        ...(stop.requestError?.kind ? { failureKind: stop.requestError.kind } : {})
      })
    })
    if (settlement.action !== 'settled' || settlement.duplicate) {
      throw new NotSettled()
    }
  })
  for (const [handle, type] of woken) {
    try {
      deps.notify(handle, type, id)
    } catch (error) {
      console.warn('[orchestration] waking for a failed worker turn failed', handle, error)
    }
  }
  return true
}

function relayRemoteAttempt(
  db: OrchestrationDb,
  dispatchId: string,
  stop: WorkerTurnStop,
  id: string,
  replay?: WorkerTurnFailureObservation
): boolean {
  if (hasRelayedWorkerReport(db, dispatchId, id)) {
    return true
  }
  const attachment = db.getRemoteDispatchAttachment(dispatchId, replay?.generation)
  if (
    !attachment ||
    attachment.terminal_handle !== stop.from ||
    (replay && !matchesSession(replay, attachment.process_incarnation)) ||
    !isWorkerStateIn(SETTLEABLE_WORKER_STATES, attachment.state) ||
    db.isWorkerStopRequested(dispatchId)
  ) {
    return false
  }
  if (db.hasOpenHelperDispatch(dispatchId) || db.hasPendingFederatedWorkerReport(dispatchId)) {
    throw new SettlementDeferred()
  }
  const failedAt = new Date().toISOString()
  const body = describeStop(stop, {
    task: attachment.task_id,
    taskId: attachment.task_id,
    dispatchId,
    taskReady: false
  })
  db.enqueueFederationRelay({
    dispatchId: attachment.dispatch_id,
    direction: 'to_home',
    kind: 'worker_done',
    messageId: id,
    payload: stringifyRedactedPayload({
      from: stop.from,
      subject: SUBJECT,
      body,
      type: 'worker_done',
      priority: 'high',
      threadId: null,
      payload: stringifyRedactedPayload({
        taskId: attachment.task_id,
        dispatchId,
        handle: stop.from,
        ...stop.requestError?.facts,
        failedAt,
        outcome: 'failed'
      })
    }),
    ...(attachment.protocol_version < ORCHESTRATION_FEDERATION_LIFECYCLE_SETTLEMENT_PROTOCOL_VERSION
      ? { settleRemoteOutcome: 'failed' as const }
      : {})
  })
  return true
}
