import { createHash, randomUUID } from 'node:crypto'
import type Database from '../../../../sqlite/sync-database'
import { mintAgentSessionOperationId } from '../../mailbox/structured-pointer/structured-pointer-operation-id'
import { runLifecycleWriteTransaction } from '../lifecycle-write-transaction-runner'
import { isCurrentWorkerEvent } from '../worker-reports/worker-report-inbox'
import type { BotHomeCommand, BotHomeEvent, BotHomeEventInput, InboxCaller } from './event-types'

export type { BotHomeCommand, BotHomeEventInput } from './event-types'

import { INSERT_HOME_EVENT, OPEN } from './schema'
const FIELDS = `id,bot_id AS botId,source,source_key AS sourceKey,operation_id AS operationId,
  message_id AS messageId,body,digest,version,state,attempt,generation,incarnation,handle,
  accepted_at AS acceptedAt,failures`
const HEAD = `SELECT seq FROM bot_home_events WHERE bot_id=? AND ${OPEN} ORDER BY seq LIMIT 1`

function eventById(db: Database.Database, id: string) {
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: FIELDS projects the private inbox schema.
  return db.prepare(`SELECT ${FIELDS} FROM bot_home_events WHERE id=? AND paused=0`).get(id) as
    | BotHomeEvent
    | undefined
}

/** Called in the source's admission transaction or in the inbox worker's own write transaction. */
function insertBotHomeEvent(db: Database.Database, input: BotHomeEventInput) {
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
  db.prepare(INSERT_HOME_EVENT).run(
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

function mailComing(db: Database.Database, botId: string): boolean {
  return (
    db
      .prepare(`SELECT 1 FROM bot_home_events WHERE bot_id=?1 AND ${OPEN} AND paused=0
          AND accepted_at IS NULL AND failures<6
        UNION ALL SELECT 1 FROM bot_home_dispatches h
          JOIN runs ON runs.id=h.run_id AND runs.consumer_generation=h.run_generation
          JOIN worker_report_receipts r ON r.dispatch_id=h.dispatch_id AND r.handled_at IS NULL
            AND r.received_at IS NULL
          JOIN messages m ON m.id=r.message_id AND m.read=0 AND m.delivery_contract<>'audit_only'
          WHERE h.bot_id=?1 AND NOT EXISTS (SELECT 1 FROM bot_home_events e
            WHERE e.bot_id=h.bot_id AND e.source='worker' AND e.source_key=r.event_id)
        LIMIT 1`)
      .get(botId) !== undefined
  )
}

// A Worker still running reports back and wakes the Home on the same work.
const WORKING = `SELECT 1 FROM bot_home_dispatches h JOIN dispatch_contexts d ON d.id=h.dispatch_id
  WHERE h.bot_id=? AND d.status IN ('pending','dispatched') LIMIT 1`
const READ_HANDOFFS = `SELECT r.message_id AS id, o.message_id IS NOT NULL AS answered
  FROM bot_home_events e JOIN bot_requests r ON r.message_id=e.message_id AND r.purpose='handoff'
  LEFT JOIN bot_request_outcomes o ON o.message_id=r.message_id
  WHERE e.bot_id=? AND e.source='mail' AND e.handle IS NOT NULL AND e.accepted_at IS NOT NULL
    AND (o.message_id IS NULL OR (o.outcome IN ('answered','posted') AND o.ended_at IS NULL))
    AND json_extract(r.record,'$.answersRequest') IS NULL`

function turnEnded(db: Database.Database, botId: string, retired: boolean): string[] {
  if (!retired && (mailComing(db, botId) || db.prepare(WORKING).get(botId))) {
    return []
  }
  const rows = db.prepare(READ_HANDOFFS).all(botId)
  const end = db.prepare(
    "UPDATE bot_request_outcomes SET ended_at=datetime('now') WHERE message_id=?"
  )
  return rows.flatMap(({ id, answered }) => {
    if (answered) {
      end.run(id)
      return []
    }
    return [String(id)]
  })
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
      const { botId, generation, incarnation, handle } = command.caller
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
          .prepare(`UPDATE bot_home_events SET state='writing',attempt=attempt+1,generation=?,incarnation=?,handle=?,next_attempt_at=?
        WHERE seq=(${HEAD}) AND id=? AND paused=0 AND next_attempt_at<=? RETURNING ${FIELDS}`)
          .get(generation, incarnation, handle, now + 60_000, botId, event.id, now) ?? null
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
    case 'home':
      db.prepare('INSERT OR REPLACE INTO bot_home_addresses(address,bot_id) VALUES(?,?)').run(
        command.address,
        command.botId
      )
      return
    case 'coming':
      return mailComing(db, command.botId)
    case 'turnEnded':
      return turnEnded(db, command.botId, command.retired)
    case 'delete':
      db.prepare('DELETE FROM bot_home_addresses WHERE bot_id=?').run(command.botId)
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
    case 'coming':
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
    case 'home':
    case 'turnEnded':
    case 'wake':
    case 'delete':
      return runLifecycleWriteTransaction(db, 'bot_home_event', () => execute(db, command))
  }
}
