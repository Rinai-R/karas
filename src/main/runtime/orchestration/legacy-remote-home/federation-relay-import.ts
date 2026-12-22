import type {
  MessageType,
  MessagePriority,
  MessageRow,
  WorkerReportOutcome,
  WorkerReportSettlement
} from '../db/orchestration-records'
import { OrchestrationError } from '../orchestration-error'
import {
  addLifecycleRejectionMarker,
  hasLifecycleRejectionMarker
} from '../db/lifecycle-rejection-marker'
import { callerMailProvenance } from '../db/messages/message-orca-provenance'
import { MESSAGE_COLUMN_LIST } from '../db/row-column-lists'
import { exposeMessageTimestamps } from '../db/utc-timestamp'
import type { OrchestrationDb } from '../db/orchestration-db'
import { updateDispatchProgressNoteInTransaction } from '../db/dispatch-context/dispatch-progress'
import { ownsTurnFailure } from '../db/dispatch-context/dispatch-worker-result'
import { workerReportObservation } from '../workers/reports/worker-report-observation'
import { formatWorkerStatusNote } from '../../rpc/methods/orchestration/messaging/worker-status-note'

export function importFederatedRelayItem(
  this: OrchestrationDb,
  params: {
    dispatchId: string
    sequence: number
    message: {
      id: string
      runId: string
      from: string
      to: string
      subject: string
      body: string
      type: MessageType
      priority: MessagePriority
      threadId?: string
      replyTo?: string
      payload?: string
    }
    lifecycle:
      | { kind: 'none' }
      | { kind: 'heartbeat'; at: string }
      | {
          kind: 'worker_report'
          taskId: string
          outcome: WorkerReportOutcome
          result: string
        }
      | { kind: 'rejected'; code: string; reason: string }
  }
): {
  message: MessageRow
  duplicate: boolean
  lifecycle?: WorkerReportSettlement | { action: 'rejected'; code: string; reason: string }
} {
  this.db.exec('BEGIN IMMEDIATE')
  try {
    const federated = this.getFederatedDispatch(params.dispatchId)
    if (!federated) {
      throw new OrchestrationError(
        'dispatch_not_found',
        `Federated Dispatch ${params.dispatchId} was not found.`
      )
    }
    const duplicate = params.sequence <= federated.to_home_imported_sequence
    let message: MessageRow | undefined
    if (duplicate && params.message.type === 'worker_done') {
      // Earlier homes saved the Dispatch but no relay sequence. Still require the same sender
      // and report contents below. Read provenance in the same lookup as the message.
      // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: explicit projection of every MessageRow column.
      const committed = this.db
        .prepare(
          `SELECT ${MESSAGE_COLUMN_LIST} FROM messages
           JOIN message_dispatch_provenance p ON p.message_id = messages.id
           WHERE messages.id = ? AND p.dispatch_id = ?
             AND COALESCE(json_extract(p.sender_snapshot, '$.relaySequence'), ?) = ?`
        )
        .get(params.message.id, params.dispatchId, params.sequence, params.sequence) as
        | MessageRow
        | undefined
      if (!committed) {
        throw new OrchestrationError(
          'request_mismatch',
          `Federated report ${params.message.id} does not match relay sequence ${params.sequence}.`
        )
      }
      message = exposeMessageTimestamps(committed)
    } else {
      message = this.getMessageById(params.message.id)
    }
    if (duplicate && !message) {
      throw new OrchestrationError(
        'operation_unknown',
        `Federated relay sequence ${params.sequence} was committed without its message.`
      )
    }
    if (!duplicate && params.sequence !== federated.to_home_imported_sequence + 1) {
      throw new OrchestrationError(
        'operation_unknown',
        `Federated relay for ${params.dispatchId} is not contiguous after sequence ${federated.to_home_imported_sequence}.`
      )
    }

    let progressUpdated = false
    if (!message) {
      message = this.insertMessage({
        ...params.message,
        senderDispatchId: params.dispatchId,
        relaySequence: params.message.type === 'worker_done' ? params.sequence : undefined
      })
      // A worker's non-reply status to its Run home records a passive progress note instead of waking.
      // Older remote hosts send replies as status with threadId and no replyTo; preserve those as waking.
      if (message.type === 'status' && !params.message.replyTo && !params.message.threadId) {
        const note = formatWorkerStatusNote(params.message.subject, params.message.body)
        progressUpdated = updateDispatchProgressNoteInTransaction(this, {
          dispatchId: params.dispatchId,
          note
        })
        this.markAsRead([message.id], { kind: 'karas' })
        message = { ...message, read: 1 }
      }
    } else if (
      (message.type === 'worker_done' && !duplicate) ||
      message.run_id !== params.message.runId ||
      message.from_handle !== params.message.from ||
      message.to_handle !== params.message.to ||
      message.type !== params.message.type
    ) {
      throw new OrchestrationError(
        'request_mismatch',
        `Federated relay message ${params.message.id} conflicts with an existing message.`
      )
    }
    if (message.type === 'question') {
      this.registerFederatedQuestion({
        messageId: message.id,
        runId: params.message.runId,
        dispatchId: params.dispatchId
      })
    }
    let lifecycle:
      | WorkerReportSettlement
      | { action: 'rejected'; code: string; reason: string }
      | undefined
    if (duplicate && message.type === 'worker_done') {
      // A retry can already own the Task. Replay the verdict committed with this message,
      // never run settlement again against the Task's current attempt.
      const payload = callerMailProvenance(params.message) ?? null
      if (message.payload && hasLifecycleRejectionMarker(message.payload)) {
        const {
          _orcaLifecycleRejection: rejection
        }: {
          _orcaLifecycleRejection: { code: string; reason: string }
        } = JSON.parse(message.payload)
        if (
          message.payload === addLifecycleRejectionMarker(payload, rejection.code, rejection.reason)
        ) {
          lifecycle = { action: 'rejected', code: rejection.code, reason: rejection.reason }
        }
      } else if (
        params.lifecycle.kind === 'worker_report' &&
        payload === message.payload &&
        message.subject === params.message.subject &&
        message.body === params.message.body
      ) {
        lifecycle = { action: 'settled', outcome: params.lifecycle.outcome, duplicate: true }
      }
      if (!lifecycle) {
        throw new OrchestrationError(
          'request_mismatch',
          `Federated report ${message.id} conflicts with its committed verdict.`
        )
      }
    } else if (params.lifecycle.kind === 'heartbeat' && !duplicate) {
      this.recordHeartbeat(params.dispatchId, params.lifecycle.at)
    } else if (params.lifecycle.kind === 'worker_report') {
      lifecycle = this.settleWorkerReportInTransaction({
        taskId: params.lifecycle.taskId,
        dispatchId: params.dispatchId,
        outcome: params.lifecycle.outcome,
        result: params.lifecycle.result,
        ...(ownsTurnFailure(params.lifecycle.result)
          ? { observation: workerReportObservation(message) }
          : {})
      })
      if (lifecycle.action === 'rejected' && !duplicate) {
        message = this.convertLifecycleMessageToRejection(
          message.id,
          lifecycle.code,
          lifecycle.reason
        ) as MessageRow
      }
    } else if (params.lifecycle.kind === 'rejected') {
      lifecycle = {
        action: 'rejected',
        code: params.lifecycle.code,
        reason: params.lifecycle.reason
      }
      if (!duplicate) {
        message = this.convertLifecycleMessageToRejection(
          message.id,
          params.lifecycle.code,
          params.lifecycle.reason
        ) as MessageRow
      }
    }
    if (!duplicate) {
      this.setFederatedHomeImportSequence(params.dispatchId, params.sequence)
    }
    this.db.exec('COMMIT')
    if (progressUpdated) {
      this.workerDockSources?.changedDispatchProgress(params.dispatchId)
    }
    return { message, duplicate, ...(lifecycle ? { lifecycle } : {}) }
  } catch (error) {
    this.db.exec('ROLLBACK')
    throw error
  }
}

export type FederationRelayImportMethods = {
  importFederatedRelayItem: typeof importFederatedRelayItem
}

export function attachFederationRelayImport(ctor: { prototype: object }): void {
  Object.assign(ctor.prototype, {
    importFederatedRelayItem
  })
}
