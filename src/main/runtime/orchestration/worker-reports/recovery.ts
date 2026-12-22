import { randomUUID } from 'node:crypto'
import type { OrcaRuntimeService } from '../../orca-runtime'
import type { OrchestrationDb } from '../db/orchestration-db'
import type { WorkerTurnFailureObservation } from '../workers/turn-stops/worker-turn-failure-settlement'

const RECOVERY_INTERVAL_MS = 30_000
const hosts = new WeakMap<OrchestrationDb, { host: ReportHost; lease: string }>()
type ReportHost = Pick<
  OrcaRuntimeService,
  'workerReports' | 'notifyMessageArrived' | 'getWorkerTurnStopReportDeps'
>

export async function persistTurnFailure(
  db: OrchestrationDb,
  observation: WorkerTurnFailureObservation
) {
  const owner = hosts.get(db)
  if (!owner) {
    throw new Error('Worker report storage is closed')
  }
  const { host, lease } = owner
  const sequence = await host.workerReports(db, {
    kind: 'record',
    observation,
    lease,
    retryAt: Date.now() + RECOVERY_INTERVAL_MS
  })
  return async () => {
    if (sequence !== null && hosts.get(db) === owner) {
      await host.workerReports(db, {
        kind: 'checkpoint',
        finished: [sequence],
        retry: [],
        retryAt: 0,
        lease
      })
    }
  }
}

export async function recoverWorkerReports(
  host: ReportHost,
  db: OrchestrationDb,
  isCurrent: () => boolean
) {
  const lease = hosts.get(db)?.lease ?? randomUUID()
  const rows = await host.workerReports(db, { kind: 'scan', now: Date.now(), lease })
  if (rows.length && isCurrent()) {
    const { replayWorkerTurnFailure } =
      await import('../workers/turn-stops/worker-turn-failure-settlement')
    const finished: number[] = []
    const retry: number[] = []
    for (const { sequence, observation } of rows) {
      if (!isCurrent()) {
        return
      }
      try {
        const current = await host.workerReports(db, { kind: 'current', sequence })
        if (!isCurrent()) {
          return
        }
        const outcome = current ? await replayWorkerTurnFailure(db, observation, host) : 'refused'
        if (outcome === 'failed') {
          retry.push(sequence)
        } else {
          finished.push(sequence)
        }
      } catch (error) {
        retry.push(sequence)
        console.warn('[worker reports] replay failed', sequence, error)
      }
    }
    if (isCurrent()) {
      await host.workerReports(db, {
        kind: 'checkpoint',
        finished,
        retry,
        retryAt: Date.now() + RECOVERY_INTERVAL_MS,
        lease
      })
    }
  }
  if (!isCurrent()) {
    return
  }
  const recovery = await host.workerReports(db, { kind: 'recover' })
  for (const handle of recovery.mailboxes) {
    if (!isCurrent()) {
      return
    }
    try {
      host.notifyMessageArrived(handle)
    } catch (error) {
      console.warn('[worker reports] mailbox wake failed', error)
    }
  }
  return recovery.overdue
}

export function startWorkerReportRecovery(
  host: ReportHost,
  db: OrchestrationDb,
  isCurrent: () => boolean,
  reconcileBotReports?: (current: () => boolean) => Promise<void>
) {
  if (db.dbPath === ':memory:' || hosts.has(db)) {
    return
  }
  hosts.set(db, { host, lease: randomUUID() })
  let timer: ReturnType<typeof setTimeout>
  const active = () => hosts.has(db) && isCurrent()
  const run = async () => {
    if (!active()) {
      return
    }
    try {
      await recoverWorkerReports(host, db, active)
      if (active()) {
        await reconcileBotReports?.(active)
      }
    } catch (error) {
      if (active()) {
        console.warn('[worker reports] recovery failed', error)
      }
    } finally {
      if (active()) {
        timer = setTimeout(run, RECOVERY_INTERVAL_MS)
        timer.unref()
      }
    }
  }
  db.onClose(() => {
    hosts.delete(db)
    clearTimeout(timer)
  })
  timer = setTimeout(run, 0)
  timer.unref()
}
