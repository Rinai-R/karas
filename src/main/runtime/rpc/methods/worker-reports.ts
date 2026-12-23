import {
  WorkerReportsPending,
  WorkerReportsReceive,
  WorkerReportsResolve,
  WorkerReportsEscalate
} from '../../../../shared/rpc-contract/worker-report-params'
import { OrchestrationError } from '../../orchestration/orchestration-error'
import type { WorkerReportScope } from '../../orchestration/db/worker-reports/worker-report-store'
import type { OrcaRuntimeService } from '../../orca-runtime'
import { defineMethod, type RpcContext } from '../core'
import { requiringOrcadFeature } from '../startup/orcad-readiness'

type Evidence =
  | { kind: 'pending'; scope: WorkerReportScope }
  | {
      kind: 'consumed'
      scope: WorkerReportScope
      sessionId: string
      eventId: string
      operationId: string
      acceptedAt?: number
    }
  | {
      kind: 'homeConsumed'
      scope: Exclude<WorkerReportScope, { host: true }>
      botId: string
      eventId: string
      version: number
      operationId: string
      acceptedAt: number
    }
  | {
      kind: 'handled'
      scope: WorkerReportScope
      eventId: string
      actionRef: string
      ownerDecision?: boolean
    }
  | { kind: 'ownerNotified'; eventId: string }

// Only a host observer can attest consumption, a committed action or a private notification.
const evidence = new WeakMap<RpcContext, Evidence>()
export function workerReportContext(runtime: OrcaRuntimeService, proof: Evidence): RpcContext {
  const context = Object.freeze({ runtime })
  evidence.set(context, proof)
  return context
}

function deny(): never {
  throw new OrchestrationError(
    'permission_denied',
    'Worker reports require matching host evidence.'
  )
}

export const WORKER_REPORT_METHODS = requiringOrcadFeature('orchestration', [
  defineMethod({
    name: 'workerReports.pending',
    permission: 'workspace',
    share: 'not-shared',
    params: WorkerReportsPending,
    handler: (params, ctx) => {
      const proof = evidence.get(ctx)
      if (proof?.kind !== 'pending') {
        return deny()
      }
      return ctx.runtime.workerReports(ctx.runtime.getOrchestrationDb(), {
        ...params,
        kind: 'pending',
        scope: proof.scope
      })
    }
  }),
  defineMethod({
    name: 'workerReports.receive',
    permission: 'workspace',
    share: 'not-shared',
    params: WorkerReportsReceive,
    handler: (params, ctx) => {
      const proof = evidence.get(ctx)
      if (
        (proof?.kind !== 'consumed' && proof?.kind !== 'homeConsumed') ||
        (proof.kind === 'homeConsumed' && proof.version !== params.version) ||
        proof.eventId !== params.eventId ||
        proof.operationId !== params.operationId
      ) {
        return deny()
      }
      return ctx.runtime.workerReports(ctx.runtime.getOrchestrationDb(), {
        ...params,
        kind: 'receive',
        scope: proof.scope,
        sessionId:
          proof.kind === 'consumed'
            ? proof.sessionId
            : 'creatorSessionId' in proof.scope
              ? proof.scope.creatorSessionId
              : undefined,
        homeBotId: proof.kind === 'homeConsumed' ? proof.botId : undefined,
        acceptedAt: proof.acceptedAt
      })
    }
  }),
  defineMethod({
    name: 'workerReports.resolve',
    permission: 'workspace',
    share: 'not-shared',
    params: WorkerReportsResolve,
    handler: (params, ctx) => {
      const proof = evidence.get(ctx)
      if (
        proof?.kind !== 'handled' ||
        proof.eventId !== params.eventId ||
        proof.actionRef !== params.actionRef
      ) {
        return deny()
      }
      return ctx.runtime.workerReports(ctx.runtime.getOrchestrationDb(), {
        ...params,
        kind: 'resolve',
        ownerDecision: proof.ownerDecision,
        scope: proof.scope
      })
    }
  }),
  defineMethod({
    name: 'workerReports.escalate',
    permission: 'workspace',
    share: 'not-shared',
    params: WorkerReportsEscalate,
    handler: (params, ctx) => {
      const proof = evidence.get(ctx)
      if (proof?.kind !== 'ownerNotified' || proof.eventId !== params.eventId) {
        return deny()
      }
      return ctx.runtime.workerReports(ctx.runtime.getOrchestrationDb(), {
        ...params,
        kind: 'escalate'
      })
    }
  })
])
