import { createHash, randomUUID } from 'node:crypto'
import type Database from '../../../../sqlite/sync-database'
import { mintAgentSessionOperationId } from '../../mailbox/structured-pointer/structured-pointer-operation-id'
import { runLifecycleWriteTransaction } from '../lifecycle-write-transaction-runner'
import { isCurrentWorkerEvent } from '../worker-reports/worker-report-inbox'
import type { BotHomeCommand, BotHomeEvent, BotHomeEventInput, InboxCaller } from './event-types'

export type { BotHomeCommand, BotHomeEventInput } from './event-types'

const OPEN = "state NOT IN ('settled','cancelled')"
export const BOT_HOME_EVENTS_SQL = `
  CREATE TABLE IF NOT EXISTS bot_home_events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT UNIQUE NOT NULL, bot_id TEXT NOT NULL, source TEXT NOT NULL, source_key TEXT NOT NULL,
    operation_id TEXT UNIQUE NOT NULL, message_id TEXT NOT NULL, body TEXT NOT NULL,
    digest TEXT NOT NULL, version INTEGER NOT NULL, state TEXT NOT NULL DEFAULT 'pending',
    attempt INTEGER NOT NULL DEFAULT 0, generation INTEGER, incarnation TEXT,
    next_attempt_at INTEGER NOT NULL DEFAULT 0, accepted_at INTEGER, chat_fingerprint TEXT,
    failures INTEGER NOT NULL DEFAULT 0, paused INTEGER NOT NULL DEFAULT 0,
    UNIQUE(bot_id,source,source_key)
  );
  CREATE INDEX IF NOT EXISTS bot_home_due ON bot_home_events(next_attempt_at,bot_id,seq) WHERE ${OPEN};
  CREATE INDEX IF NOT EXISTS bot_home_pending ON bot_home_events(bot_id,seq) WHERE ${OPEN};
  CREATE TABLE IF NOT EXISTS bot_home_automation_replies (
    event_id TEXT PRIMARY KEY REFERENCES bot_home_events(id) ON DELETE CASCADE, reply TEXT NOT NULL
  );
`
const FIELDS = `id,bot_id AS botId,source,source_key AS sourceKey,operation_id AS operationId,
  message_id AS messageId,body,digest,version,state,attempt,generation,incarnation,
  accepted_at AS acceptedAt,failures`
const HEAD = `SELECT seq FROM bot_home_events WHERE bot_id=? AND ${OPEN} ORDER BY seq LIMIT 1`

function eventById(db: Database.Database, id: string) {
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: FIELDS projects the private inbox schema.
  return db.prepare(`SELECT ${FIELDS} FROM bot_home_events WHERE id=? AND paused=0`).get(id) as
    | BotHomeEvent
    | undefined
}

/** Called in the source's admission transaction or in the inbox worker's own write transaction. */
export function insertBotHomeEvent(db: Database.Database, input: BotHomeEventInput) {
  const { botId, source, sourceKey, messageId, body, version = 0 } = input
  const previous = db
    .prepare(`SELECT id,message_id,digest,accepted_at,version,operation_id FROM bot_home_events
    WHERE bot_id=? AND source=? AND source_key=?`)
    .get(botId, source, sourceKey)
  const digest = createHash('sha256').update(body).digest('hex')
  if (
    previous &&
    (source !== 'worker' ||
      (previous.digest === digest &&
        previous.message_id === messageId &&
        previous.version === version))
  ) {
    return {
      id: String(previous.id),
      operationId: String(previous.operation_id),
      acceptedAt: typeof previous.accepted_at === 'number' ? previous.accepted_at : null
    }
  }
  if (source === 'worker' && !isCurrentWorkerEvent(db, { ...input, version })) {
    throw new Error('bot_worker_event_stale')
  }
  if (previous) {
    db.prepare('DELETE FROM bot_home_events WHERE id=?').run(previous.id)
  }
  const id = randomUUID()
  const operationId = input.operationId ?? mintAgentSessionOperationId(Date.now())
  db.prepare(`INSERT INTO bot_home_events(id,bot_id,source,source_key,operation_id,message_id,body,digest,version)
    VALUES(?,?,?,?,?,?,?,?,?)`).run(
    id,
    botId,
    source,
    sourceKey,
    operationId,
    messageId,
    body,
    digest,
    version
  )
  db.prepare(`UPDATE bot_home_events SET paused=0 WHERE bot_id=? AND ${OPEN} AND paused=1`).run(
    botId
  )
  return { id, operationId, acceptedAt: null }
}

function cancel(db: Database.Database, id: string) {
  db.prepare(
    "UPDATE bot_home_events SET state='cancelled',body='' WHERE id=? AND accepted_at IS NULL"
  ).run(id)
}

function current(db: Database.Database, event: BotHomeEvent) {
  if (
    event.digest !== createHash('sha256').update(event.body).digest('hex') ||
    (event.source === 'worker' && !isCurrentWorkerEvent(db, event))
  ) {
    cancel(db, event.id)
    return false
  }
  return true
}

function authorized(db: Database.Database, id: string, caller: InboxCaller) {
  const event = eventById(db, id)
  if (
    !event ||
    event.botId !== caller.botId ||
    event.generation !== caller.generation ||
    event.incarnation !== caller.incarnation ||
    event.state === 'cancelled' ||
    event.state === 'pending'
  ) {
    return null
  }
  return event.acceptedAt !== null || current(db, event) ? event : null
}

function execute(db: Database.Database, command: BotHomeCommand) {
  const now = Date.now()
  switch (command.kind) {
    case 'insert':
      return insertBotHomeEvent(db, command.input)
    case 'due':
      return db
        .prepare(`SELECT bot_id FROM bot_home_events b WHERE ${OPEN} AND paused=0 AND next_attempt_at<=?
        AND seq=(SELECT seq FROM bot_home_events WHERE bot_id=b.bot_id AND ${OPEN} ORDER BY seq LIMIT 1)`)
        .all(now)
        .map((row) => String(row.bot_id))
    case 'head':
      return (
        db
          .prepare(
            `SELECT ${FIELDS} FROM bot_home_events WHERE seq=(${HEAD}) AND paused=0 AND next_attempt_at<=?`
          )
          .get(command.botId, now) ?? null
      )
    case 'claim': {
      const { botId, generation, incarnation } = command.caller
      const event = eventById(db, command.id)
      if (
        !event ||
        event.attempt !== command.attempt ||
        event.botId !== botId ||
        event.acceptedAt !== null ||
        !current(db, event)
      ) {
        return null
      }
      return (
        db
          .prepare(`UPDATE bot_home_events SET state='writing',attempt=attempt+1,generation=?,incarnation=?,next_attempt_at=?
        WHERE seq=(${HEAD}) AND id=? AND paused=0 AND next_attempt_at<=? RETURNING ${FIELDS}`)
          .get(generation, incarnation, now + 60_000, botId, event.id, now) ?? null
      )
    }
    case 'writing': {
      const event = eventById(db, command.id)
      return event?.state === 'writing' && event.attempt === command.attempt && current(db, event)
    }
    case 'read':
      return authorized(db, command.id, command.caller)
    case 'ack': {
      const event = authorized(db, command.id, command.caller)
      if (!event || event.attempt !== command.attempt) {
        return null
      }
      if (event.acceptedAt !== null) {
        return event.acceptedAt
      }
      const state = event.source === 'mail' || event.source === 'topic' ? 'accepted' : 'settled'
      db.prepare(
        `UPDATE bot_home_events SET state=?,accepted_at=?,chat_fingerprint=?,next_attempt_at=0,paused=0,failures=0 WHERE id=?`
      ).run(state, command.acceptedAt ?? now, command.chatFingerprint ?? null, event.id)
      return command.acceptedAt ?? now
    }
    case 'status':
      return (
        db
          .prepare('SELECT state,accepted_at AS acceptedAt FROM bot_home_events WHERE id=?')
          .get(command.id) ?? null
      )
    case 'acceptance':
      return (
        db
          .prepare(
            `SELECT ${FIELDS} FROM bot_home_events WHERE bot_id=? AND operation_id=? AND accepted_at IS NOT NULL`
          )
          .get(command.botId, command.operationId) ?? null
      )
    case 'settle':
      db.prepare("UPDATE bot_home_events SET state='settled' WHERE id=? AND state='accepted'").run(
        command.id
      )
      return
    case 'written':
      db.prepare(`UPDATE bot_home_events SET state='awaiting_ack',next_attempt_at=?,failures=failures+1
        WHERE id=? AND state='writing' AND attempt=?`).run(
        now + command.delayMs,
        command.id,
        command.attempt
      )
      return
    case 'retry':
      db.prepare(`UPDATE bot_home_events SET next_attempt_at=?,failures=failures+1
        WHERE id=? AND attempt=? AND ${OPEN} AND (accepted_at IS NOT NULL)=?`).run(
        now + command.delayMs,
        command.id,
        command.attempt,
        Number(!!command.settling)
      )
      return
    case 'cancel':
      cancel(db, command.id)
      return
    case 'count':
      return Number(
        db
          .prepare(`SELECT COUNT(*) AS count FROM bot_home_events WHERE bot_id=? AND ${OPEN}`)
          .get(command.botId)?.count
      )
    case 'pause':
      db.prepare(
        `UPDATE bot_home_events SET paused=1 WHERE bot_id=? AND ${OPEN} AND accepted_at IS NULL`
      ).run(command.botId)
      return
    case 'wake':
      db.prepare(`UPDATE bot_home_events SET paused=0,failures=0,
        next_attempt_at=CASE WHEN state='pending' THEN 0 ELSE next_attempt_at END
        WHERE bot_id=? AND ${OPEN} AND (paused=1 OR (failures>=6 AND next_attempt_at<=?) OR state='pending')`).run(
        command.botId,
        now
      )
      return
    case 'delete':
      db.prepare('DELETE FROM bot_home_events WHERE bot_id=?').run(command.botId)
      return undefined
  }
}

export function runBotHomeCommand(db: Database.Database, command: BotHomeCommand) {
  switch (command.kind) {
    case 'due':
    case 'head':
    case 'status':
    case 'count':
    case 'acceptance':
      return execute(db, command)
    case 'insert':
    case 'claim':
    case 'writing':
    case 'written':
    case 'retry':
    case 'read':
    case 'ack':
    case 'settle':
    case 'cancel':
    case 'pause':
    case 'wake':
    case 'delete':
      return runLifecycleWriteTransaction(db, 'bot_home_event', () => execute(db, command))
  }
}
