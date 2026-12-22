import {
  lineageLiveSession,
  readAgentSessionRecordStore
} from '../runtime/orchestration/addressing/session-lineage/structured-session-lineage'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { OrchestrationDb } from '../runtime/orchestration/db/orchestration-db'
import type { WorkerReportReceipt } from '../runtime/orchestration/db/worker-reports/worker-report-store'
import type { BotReportFacts } from '../runtime/orchestration/worker-reports/bot-report-facts'
import { WORKER_REPORT_METHODS, workerReportContext } from '../runtime/rpc/methods/worker-reports'
import { withTimeout } from '../../shared/concurrency/promise-timeout-fallback'
import { isOrcaSessionId } from '../../shared/agent-session/identity/orca-session-address'
import { botOfSession } from './bot-session-tabs'
import { consumedWorkerReport } from './bot-worker-report-consumption'
import { reportItemDecision } from './bot-worker-report-action'
import {
  alertKey,
  receiptId,
  ensureWorkerReportAlert,
  reconcileWorkerReportAlerts
} from './bot-worker-report-alert'

const pending = WORKER_REPORT_METHODS.find((m) => m.name === 'workerReports.pending')!
const receive = WORKER_REPORT_METHODS.find((m) => m.name === 'workerReports.receive')!
const resolve = WORKER_REPORT_METHODS.find((m) => m.name === 'workerReports.resolve')!
const escalate = WORKER_REPORT_METHODS.find((m) => m.name === 'workerReports.escalate')!
const cursors = new WeakMap<OrchestrationDb, string>()

type Sweep = { runtime: OrcaRuntimeService; db: OrchestrationDb; active: () => boolean }

async function processReport(
  { runtime, db, active }: Sweep,
  report: WorkerReportReceipt,
  fact: BotReportFacts
) {
  const { sessionId, operationId, retryId } = fact
  if (!isOrcaSessionId(sessionId)) {
    return
  }
  const records = readAgentSessionRecordStore()
  const target = records ? lineageLiveSession(records, sessionId)?.sessionId : null
  const bot = target ? botOfSession(runtime.bots, target) : null
  const botId = fact.botId ?? bot?.id
  if (!botId || !runtime.bots.list().some((entry) => entry.id === botId)) {
    return
  }
  const { eventId, dispatchId, runId, messageId, originRef } = report
  if (
    !fact.botId &&
    !(await runtime.workerReports(db, { kind: 'bindBot', dispatchId, sessionId, botId }))
  ) {
    return
  }
  const scope = { runId, creatorSessionId: sessionId }
  const linked =
    fact.privateItem && originRef?.startsWith('bot-item:')
      ? originRef.slice('bot-item:'.length)
      : null
  let row = report
  if (
    row.receivedAt === null &&
    messageId &&
    operationId &&
    target &&
    bot?.id === botId &&
    active()
  ) {
    const acceptedAt = await withTimeout(
      consumedWorkerReport(target, operationId, messageId),
      2000,
      null
    )
    if (
      acceptedAt !== null &&
      acceptedAt >= row.observedAt &&
      acceptedAt <= Date.now() &&
      active() &&
      botOfSession(runtime.bots, target)?.id === botId
    ) {
      row = await receive.handler(
        { eventId, operationId, version: row.version },
        workerReportContext(runtime, {
          kind: 'consumed',
          scope,
          eventId,
          sessionId,
          operationId,
          acceptedAt
        })
      )
    }
  }
  if (!active()) {
    return
  }
  const store =
    linked || row.receivedAt !== null || row.escalatedAt !== null || row.dueAt <= Date.now()
      ? await runtime.botItems.existingStore(false)
      : null
  const decision =
    retryId && row.kind === 'failed' && row.receivedAt !== null
      ? { actionRef: `retry:${retryId}`, ownerDecision: false }
      : store
        ? await reportItemDecision(store, row, botId, sessionId, linked)
        : null
  if (!active()) {
    return
  }
  const change = { eventId, version: row.version }
  if (decision) {
    await resolve.handler(
      { ...change, actionRef: decision.actionRef },
      workerReportContext(runtime, { kind: 'handled', scope, eventId, ...decision })
    )
    return
  }
  if (row.escalatedAt !== null || (row.kind !== 'unknown' && row.dueAt > Date.now())) {
    return
  }
  if ((await ensureWorkerReportAlert(runtime, botId, row, linked)) && active()) {
    await escalate.handler(change, workerReportContext(runtime, { kind: 'ownerNotified', eventId }))
  }
}

export async function reconcileBotReports(
  runtime: OrcaRuntimeService,
  db: OrchestrationDb,
  active: () => boolean
) {
  const page = await pending.handler(
    { cursor: cursors.get(db), limit: 100 },
    workerReportContext(runtime, { kind: 'pending', scope: { host: true, botsOnly: true } })
  )
  if (!active()) {
    return
  }
  const facts = (eventIds: string[]) => runtime.workerReports(db, { kind: 'botFacts', eventIds })
  const byId = new Map(
    (await facts(page.items.map((item) => item.eventId))).map((fact) => [fact.eventId, fact])
  )
  const sweep = { runtime, db, active }
  for (const row of page.items) {
    if (!active()) {
      return
    }
    const fact = byId.get(row.eventId)
    if (fact) {
      try {
        await processReport(sweep, row, fact)
      } catch (error) {
        if (active()) {
          console.warn('[worker reports] receipt reconciliation deferred', row.eventId, error)
        }
      }
    }
  }
  if (!active()) {
    return
  }
  if (page.nextCursor) {
    cursors.set(db, page.nextCursor)
  } else {
    cursors.delete(db)
  }
  await reconcileWorkerReportAlerts(runtime, async (ids) => {
    const rows = await facts(ids.map(receiptId))
    return new Set(active() ? rows.map((r) => alertKey(r.eventId, r.received)) : ids)
  })
}
