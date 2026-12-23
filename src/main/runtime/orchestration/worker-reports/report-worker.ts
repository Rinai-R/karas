import { bindReportBot, botReportFacts } from './bot-report-facts'
import { runBotHomeCommand } from '../db/bot-home/events'
import Database from '../../../sqlite/sync-database'
import { runLifecycleWriteTransaction } from '../db/lifecycle-write-transaction-runner'
import { runWorkerReportCommand } from '../db/worker-reports/worker-report-store'
import type { ReportCommand } from './report-client'

// The queue is private to the host. Only the worker opens this connection.
export function openWorkerReports(path: string) {
  const db = new Database(path, { fileMustExist: true, timeout: 5000 })
  try {
    db.exec('PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL')
    return {
      call(op: string, args: readonly unknown[]) {
        if (op !== 'run') {
          return { found: false }
        }
        // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the host report client is the only producer of this private worker command.
        return { found: true, value: execute(db, args[0] as ReportCommand) }
      },
      shrinkMemory: () => db.pragma('shrink_memory'),
      dispose: () => db.close()
    }
  } catch (error) {
    db.close()
    throw error
  }
}

function execute(db: Database.Database, command: ReportCommand) {
  switch (command.kind) {
    case 'botHome':
      return runBotHomeCommand(db, command.command)
    case 'botFacts':
      return botReportFacts(db, command.eventIds)
    case 'bindBot':
      return bindReportBot(db, command.dispatchId, command.sessionId, command.botId)
    case 'record': {
      const row = command.observation
      const saved = db
        .prepare(`INSERT INTO worker_failure_observations
        (dispatch_id,session_id,request_id,remote,sender,agent,generation,lease,retry_at)
        SELECT ?,?,?,?,?,?,generation,?,? FROM (SELECT (SELECT generation FROM worker_presence WHERE dispatch_id = ?) AS generation)
        WHERE ? = 1 OR generation IS ?
        ON CONFLICT(dispatch_id,session_id,request_id) DO UPDATE SET lease=excluded.lease,retry_at=excluded.retry_at
        WHERE generation IS excluded.generation RETURNING sequence`)
        .get(
          row.dispatchId,
          row.sessionId,
          row.requestId,
          Number(row.remote),
          row.from,
          row.agent,
          command.lease,
          command.retryAt,
          row.dispatchId,
          Number(row.remote),
          row.generation
        )
      return saved ? Number(saved.sequence) : null
    }
    case 'current': {
      return Boolean(
        db
          .prepare(`SELECT 1 FROM worker_failure_observations f
        LEFT JOIN worker_presence p ON p.dispatch_id=f.dispatch_id
        WHERE f.sequence=? AND f.generation IS p.generation`)
          .get(command.sequence)
      )
    }
    case 'scan':
      return db
        .prepare(`SELECT sequence, dispatch_id, session_id, request_id, remote, sender, agent, generation
        FROM worker_failure_observations WHERE lease <> ? OR retry_at <= ? ORDER BY retry_at, sequence LIMIT 32`)
        .all(command.lease, command.now)
        .map((row) => ({
          sequence: Number(row.sequence),
          observation: {
            dispatchId: String(row.dispatch_id),
            sessionId: String(row.session_id),
            requestId: String(row.request_id),
            remote: row.remote === 1,
            from: String(row.sender),
            agent: String(row.agent),
            generation: row.generation === null ? null : Number(row.generation)
          }
        }))
    case 'checkpoint':
      runLifecycleWriteTransaction(db, 'report_checkpoint', () => {
        const remove = db.prepare('DELETE FROM worker_failure_observations WHERE sequence = ?')
        const defer = db.prepare(
          'UPDATE worker_failure_observations SET retry_at = ?, lease = ? WHERE sequence = ?'
        )
        for (const seq of command.finished) {
          remove.run(seq)
        }
        for (const seq of command.retry) {
          defer.run(command.retryAt, command.lease, seq)
        }
      })
      return
    case 'pending':
    case 'recover':
    case 'receive':
    case 'resolve':
    case 'escalate':
      return runWorkerReportCommand(db, command)
  }
}
