import type { BotReportFacts } from './bot-report-facts'
import type { BotHomeCommand } from '../db/bot-home/events'
import type { BotsDbWorkerClient } from '../../../bots/db-worker/bots-db-worker-client'
import type { OrchestrationDb } from '../db/orchestration-db'
import type {
  WorkerReportCommand,
  WorkerReportPage,
  WorkerReportReceipt,
  WorkerReportRecovery
} from '../db/worker-reports/worker-report-store'
import type { WorkerTurnFailureObservation } from '../workers/turn-stops/worker-turn-failure-settlement'

export type ReportCommand =
  | WorkerReportCommand
  | { kind: 'botHome'; command: BotHomeCommand }
  | { kind: 'botFacts'; eventIds: string[] }
  | { kind: 'bindBot'; dispatchId: string; sessionId: string; botId: string }
  | { kind: 'record'; observation: WorkerTurnFailureObservation; lease: string; retryAt: number }
  | { kind: 'scan'; now: number; lease: string }
  | { kind: 'current'; sequence: number }
  | { kind: 'checkpoint'; finished: number[]; retry: number[]; retryAt: number; lease: string }

type Results = {
  botHome: unknown
  botFacts: BotReportFacts[]
  bindBot: boolean
  pending: WorkerReportPage
  receive: WorkerReportReceipt
  resolve: WorkerReportReceipt
  escalate: WorkerReportReceipt
  recover: WorkerReportRecovery
  scan: { sequence: number; observation: WorkerTurnFailureObservation }[]
  checkpoint: void
  record: number | null
  current: boolean
}

export function workerReportClient(client: Pick<BotsDbWorkerClient, 'call'>) {
  return <C extends ReportCommand>(
    db: Pick<OrchestrationDb, 'dbPath'>,
    command: C
  ): Promise<Results[C['kind']]> => {
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the internal worker returns the result of the matching command.
    return client.call('workerReports', db.dbPath, 'run', [command]) as Promise<Results[C['kind']]>
  }
}
