import {
  CAPTURE_BOT_HOME_DISPATCH,
  KEEP_BOT_HOME_DISPATCHES,
  TERMINAL_DIRECT
} from '../bot-home/dispatches'

// The dispatch id is the execution id. A retry has a new dispatch, a reconnect does not.
export const WORKER_REPORT_SCHEMA_SQL = `
CREATE TABLE IF NOT EXISTS worker_report_origins (
  dispatch_id TEXT PRIMARY KEY,
  creator_session_id TEXT,
  creator_dispatch_id TEXT,
  creator_generation INTEGER,
  origin_ref TEXT,
  run_generation INTEGER,
  stop_requested_at INTEGER
);
CREATE TABLE IF NOT EXISTS worker_report_bots (
 dispatch_id TEXT PRIMARY KEY REFERENCES dispatch_contexts(id) ON DELETE CASCADE,
 bot_id TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS worker_report_receipts (
  event_id TEXT PRIMARY KEY DEFAULT ('report_' || lower(hex(randomblob(16)))),
  dispatch_id TEXT NOT NULL,
  attempt_id TEXT NOT NULL,
  run_id TEXT NOT NULL,
  task_id TEXT NOT NULL,
  origin_ref TEXT,
  kind TEXT NOT NULL CHECK(kind IN ('succeeded','failed','cancelled','blocked','unknown')),
  reason TEXT NOT NULL,
  episode INTEGER NOT NULL,
  source_ref TEXT NOT NULL,
  message_id TEXT,
  observed_at INTEGER NOT NULL,
  last_evidence_at INTEGER,
  stop_requested_at INTEGER,
  due_at INTEGER NOT NULL,
  received_at INTEGER,
  operation_id TEXT,
  handled_at INTEGER,
  disposition_ref TEXT,
  escalated_at INTEGER,
  version INTEGER NOT NULL DEFAULT 1,
  UNIQUE(dispatch_id, attempt_id, kind, episode)
);
CREATE UNIQUE INDEX IF NOT EXISTS worker_report_terminal ON worker_report_receipts(dispatch_id)
  WHERE kind IN ('succeeded','failed','cancelled');
CREATE UNIQUE INDEX IF NOT EXISTS worker_report_message ON worker_report_receipts(message_id)
  WHERE message_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS worker_report_pending ON worker_report_receipts(event_id)
  WHERE handled_at IS NULL;
CREATE INDEX IF NOT EXISTS worker_report_run ON worker_report_receipts(run_id, event_id)
  WHERE handled_at IS NULL;
CREATE TABLE IF NOT EXISTS worker_report_scan (
  id INTEGER PRIMARY KEY CHECK(id = 1),
  installed_at INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
  history TEXT NOT NULL,
  active TEXT NOT NULL,
  pending TEXT NOT NULL
);
INSERT INTO worker_report_scan(id, history, active, pending)
  SELECT 1, '', '', '' WHERE NOT EXISTS (SELECT 1 FROM worker_report_scan);
`

// Reuse the exact mailbox the original creator still owns. For a chat, a rebind, even back to the
// same address, fences this worker. A delegated worker can only wake its original parent.
export const ORIGINAL_MAILBOX = `CASE
  WHEN o.creator_session_id IS NULL AND EXISTS (
    SELECT 1 FROM bot_home_dispatches h JOIN dispatch_contexts d ON d.id=h.dispatch_id
    WHERE h.dispatch_id=o.dispatch_id AND ${TERMINAL_DIRECT}
  ) THEN 'run:' || runs.id
  WHEN o.creator_session_id IS NULL THEN NULL
  WHEN o.creator_dispatch_id IS NOT NULL THEN (
    SELECT 'dispatch:' || parent.id FROM dispatch_contexts parent
    WHERE parent.id = o.creator_dispatch_id AND parent.run_id = runs.id
      AND parent.consumer_generation = o.creator_generation
      AND parent.assignee_karas_session_id = o.creator_session_id
      AND parent.status IN ('pending','dispatched'))
  WHEN runs.legacy = 0 AND runs.consumer_generation = o.run_generation
    AND runs.coordinator_karas_session_id_generation = o.run_generation
    AND runs.coordinator_karas_session_id = o.creator_session_id
    AND NOT EXISTS (SELECT 1 FROM peer_runs WHERE run_id = runs.id)
  THEN 'run:' || runs.id END`

function deadline(value: string | undefined, fallback: number) {
  const ms = Number(value)
  return Number.isSafeInteger(ms) && ms > 0 && ms <= 2147483647 ? ms : fallback
}
const RECEIVE_MS = deadline(process.env.KARAS_WORKER_REPORT_RECEIVE_MS, 5 * 60_000)
export const HANDLE_MS = deadline(process.env.KARAS_WORKER_REPORT_HANDLE_MS, 15 * 60_000)
const NOW = "CAST(unixepoch('subsec') * 1000 AS INTEGER)"
const DISPATCH = `dispatch_contexts d
  LEFT JOIN worker_report_origins o ON o.dispatch_id = d.id
  LEFT JOIN worker_dispatches w ON w.dispatch_id = d.id`
const INSERT = `INSERT INTO worker_report_receipts (
  dispatch_id, attempt_id, run_id, task_id, origin_ref, stop_requested_at,
  kind, reason, episode, source_ref, message_id, observed_at, due_at, last_evidence_at
) SELECT d.id, d.id, d.run_id, d.task_id, o.origin_ref, o.stop_requested_at,`
const TERMINAL = "('completed','failed','circuit_broken')"
const ENDED = `COALESCE(CAST(unixepoch(d.completed_at, 'subsec') * 1000 AS INTEGER), ${NOW})`
const STOPPED = `(w.state = 'stopped' OR (w.state IS NULL AND d.last_failure = 'stopped')
  OR (o.stop_requested_at IS NOT NULL AND w.state = 'failed' AND w.stage = 'process_exited'))`

// Both the foreground writer and the bounded worker rescan use the same settlement rules.
export function terminalReports(where: string): string {
  return `${INSERT}
    CASE WHEN d.status = 'completed' THEN 'succeeded' WHEN ${STOPPED} THEN 'cancelled' ELSE 'failed' END,
    CASE WHEN d.status = 'completed' THEN 'completed' WHEN ${STOPPED} THEN 'stopped'
         WHEN o.stop_requested_at IS NOT NULL THEN 'stopRequested'
         WHEN d.status = 'circuit_broken' THEN 'circuitBroken' ELSE 'failed' END,
    1, 'dispatch:' || d.id, NULL, ${ENDED}, ${ENDED} + ${RECEIVE_MS}, ${ENDED}
  FROM ${DISPATCH}
  WHERE ${where} AND d.status IN ${TERMINAL}
    AND (d.status = 'completed' OR w.state IS NULL OR w.state NOT IN ('stopping','stop_unknown'))
    AND NOT EXISTS (SELECT 1 FROM worker_report_receipts r WHERE r.dispatch_id = d.id
      AND r.kind IN ('succeeded','failed','cancelled'))
  ON CONFLICT DO NOTHING;`
}

const PAYLOAD = "CASE WHEN json_valid(m.payload) THEN m.payload ELSE '{}' END"
const FAILURE_KIND = `json_extract(${PAYLOAD}, '$.failureKind')`
const REPORT_MAIL = `JOIN message_dispatch_provenance p ON p.dispatch_id = d.id
  JOIN messages m ON m.id = p.message_id`
const MAIL_FOR_DISPATCH = `m.delivery_contract <> 'audit_only' AND m.run_id = d.run_id
  AND p.dispatch_id = d.id AND p.task_id = d.task_id
  AND (m.to_handle = 'run:' || d.run_id OR m.to_handle = 'dispatch:' || d.creator_dispatch_id)`
const MAILED = `CAST(unixepoch(m.created_at, 'subsec') * 1000 AS INTEGER)`

const BLOCKED_MAIL = `json_extract(${PAYLOAD}, '$.dispatchId') = d.id
    AND json_extract(${PAYLOAD}, '$.outcome') IS NULL
    AND json_extract(${PAYLOAD}, '$.autoContinued') IS NOT 1
    AND json_extract(${PAYLOAD}, '$.orcaContinues') IS NOT 1
    AND (json_extract(${PAYLOAD}, '$.turnOutcome') IN ('failure','interruption')
      OR json_extract(${PAYLOAD}, '$.stopReason') = 'start-blocked')`

export function retireReports(where: string): string[] {
  const stopped = `(o.stop_requested_at IS NOT NULL OR w.state IN ('stopping','stop_unknown','stopped') OR d.last_failure='stopped')`
  const corrected = `(d.status='completed' AND d.last_failure='agent_prompt_stalled')`
  const obsolete = `(m.type='escalation' AND ${BLOCKED_MAIL} AND (${stopped} OR ${corrected}))`
  const failed = `(${corrected} AND (json_extract(${PAYLOAD},'$.outcome')='failed' OR m.id IN (SELECT message_id FROM worker_report_receipts WHERE dispatch_id=d.id AND kind='failed')))`
  return [
    `UPDATE messages SET delivery_contract='audit_only' WHERE id IN (
 SELECT m.id FROM ${DISPATCH} ${REPORT_MAIL} WHERE ${where} AND ${MAIL_FOR_DISPATCH}
 AND m.type IN ('escalation','worker_done') AND ((m.read=0 AND ${obsolete}) OR ${failed}));`,
    `UPDATE worker_report_receipts SET handled_at=${NOW},disposition_ref='attempt:superseded',version=version+1
 WHERE kind='blocked' AND handled_at IS NULL AND dispatch_id IN (
 SELECT d.id FROM ${DISPATCH} WHERE ${where} AND (${stopped} OR d.status IN ${TERMINAL}));`,
    `DELETE FROM worker_report_receipts WHERE kind='failed' AND dispatch_id IN (
 SELECT d.id FROM dispatch_contexts d WHERE ${where} AND ${corrected});`
  ]
}

export function blockedReports(where: string): string {
  return `${INSERT}
    'blocked', CASE WHEN ${FAILURE_KIND} IN ('providerRejected','providerUnavailable',
      'providerResponseFailed','notSignedIn','usageLimitReached') THEN ${FAILURE_KIND} ELSE 'blocked' END,
    m.sequence, 'message:' || m.id, m.id, ${MAILED}, ${MAILED} + ${RECEIVE_MS}, ${MAILED}
  FROM ${DISPATCH} ${REPORT_MAIL}
  WHERE ${where} AND ${MAIL_FOR_DISPATCH} AND m.type = 'escalation'
    AND d.status IN ('pending','dispatched') AND o.stop_requested_at IS NULL
    AND (w.state IS NULL OR w.state NOT IN ('stopping','stop_unknown','stopped'))
    AND ${BLOCKED_MAIL}
    AND NOT EXISTS (SELECT 1 FROM worker_report_receipts r WHERE r.message_id = m.id)
  ON CONFLICT DO NOTHING;`
}

// Mail can precede settlement or follow it. Only attach reports from the recorded sender.
export function linkTerminalMail(where: string): string {
  return `UPDATE worker_report_receipts SET message_id = (
      SELECT m.id FROM dispatch_contexts d ${REPORT_MAIL}
      WHERE d.id = worker_report_receipts.dispatch_id AND ${MAIL_FOR_DISPATCH}
        AND ((m.type = 'worker_done' AND COALESCE(json_extract(${PAYLOAD}, '$.outcome'), kind) = kind)
          OR (m.type = 'escalation' AND kind = 'failed'
          AND (json_extract(${PAYLOAD}, '$.outcome') = 'failed'
            OR json_extract(${PAYLOAD}, '$.stopReason') IN ('exited','lost','never-ready','start-failed'))))
      ORDER BY m.sequence DESC LIMIT 1
    ) WHERE ${where} AND kind IN ('succeeded','failed') AND message_id IS NULL;`
}

export function unknownReport(
  where: string,
  reason: string,
  observed: string,
  evidence: string
): string {
  return `${INSERT}
    'unknown', ${reason},
    1 + COALESCE((SELECT MAX(r.episode) FROM worker_report_receipts r
      WHERE r.dispatch_id = d.id AND r.attempt_id = d.id AND r.kind = 'unknown'), 0),
    'dispatch:' || d.id, NULL, ${observed}, ${observed}, ${evidence}
  FROM ${DISPATCH} WHERE ${where} AND d.status IN ('pending','dispatched')
    AND NOT EXISTS (SELECT 1 FROM worker_report_receipts r WHERE r.dispatch_id = d.id
      AND r.kind = 'unknown' AND r.last_evidence_at IS ${evidence})
    AND NOT EXISTS (SELECT 1 FROM worker_report_receipts r WHERE r.dispatch_id = d.id
      AND r.kind = 'unknown' AND r.handled_at IS NULL)
  ON CONFLICT DO NOTHING;`
}

export function clearUnknown(where: string, now: string): string {
  return `UPDATE worker_report_receipts SET handled_at = ${now}, disposition_ref = 'evidence:restored',
    version = version + 1 WHERE ${where} AND kind = 'unknown' AND handled_at IS NULL;`
}

const MESSAGE_DISPATCH =
  '(SELECT dispatch_id FROM message_dispatch_provenance WHERE message_id = NEW.id)'
const WORKER_TIME = `CAST(unixepoch(NEW.updated_at, 'subsec') * 1000 AS INTEGER)`
const UNKNOWN_WORKER = "d.id = NEW.dispatch_id AND NEW.state IN ('start_unknown','stop_unknown')"
const WORKER_STATE = `
  INSERT INTO worker_report_origins(dispatch_id, stop_requested_at)
    SELECT NEW.dispatch_id, ${WORKER_TIME} WHERE NEW.state IN ('stopping','stop_unknown','stopped')
    ON CONFLICT(dispatch_id) DO UPDATE SET stop_requested_at = excluded.stop_requested_at
      WHERE stop_requested_at IS NULL;
  ${clearUnknown("dispatch_id = NEW.dispatch_id AND reason = 'stale' AND NEW.state IN ('stopping','stop_unknown','start_unknown')", WORKER_TIME)}
  ${unknownReport(UNKNOWN_WORKER, 'NEW.state', WORKER_TIME, WORKER_TIME)}
  ${clearUnknown("dispatch_id = NEW.dispatch_id AND NEW.state = 'ready'", WORKER_TIME)}
  ${retireReports('d.id = NEW.dispatch_id').join('\n')}
  ${terminalReports('d.id = NEW.dispatch_id')}
`
const SETTLED = `
  ${retireReports('d.id = NEW.id').join('\n')}
  ${terminalReports('d.id = NEW.id')}
  ${linkTerminalMail('dispatch_id = NEW.id')}
  ${clearUnknown('dispatch_id = NEW.id', NOW)}
`

// Install on each orchestration writer after migration. TEMP leaves older schema rebuilds free
// to drop the columns named here. The independent worker connection repairs missed writes.
export const WORKER_REPORT_TRIGGERS_SQL = `
CREATE INDEX IF NOT EXISTS worker_report_active ON dispatch_contexts(id)
  WHERE status IN ('pending','dispatched');
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_origin AFTER INSERT ON main.dispatch_contexts
BEGIN
  INSERT INTO worker_report_origins(dispatch_id, creator_session_id, creator_dispatch_id,
    creator_generation, origin_ref, run_generation)
    SELECT NEW.id, NEW.creator_karas_session_id, NEW.creator_dispatch_id,
      (SELECT consumer_generation FROM dispatch_contexts WHERE id = NEW.creator_dispatch_id),
      NEW.origin_ref, r.consumer_generation FROM runs r WHERE r.id = NEW.run_id
    ON CONFLICT DO NOTHING;
  ${CAPTURE_BOT_HOME_DISPATCH}
END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_home_run_moved AFTER UPDATE OF consumer_generation ON main.runs
WHEN NEW.consumer_generation IS NOT OLD.consumer_generation
BEGIN ${KEEP_BOT_HOME_DISPATCHES}
END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_terminal_insert AFTER INSERT ON main.dispatch_contexts
WHEN NEW.status IN ${TERMINAL}
BEGIN ${SETTLED} END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_terminal_update AFTER UPDATE OF status ON main.dispatch_contexts
WHEN NEW.status IN ${TERMINAL} AND NEW.status IS NOT OLD.status
BEGIN ${SETTLED} END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_state_insert AFTER INSERT ON main.worker_dispatches
WHEN NEW.state IN ('stopping','stop_unknown','stopped','start_unknown')
BEGIN ${WORKER_STATE} END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_state_change AFTER UPDATE OF state ON main.worker_dispatches
WHEN NEW.state IS NOT OLD.state AND (NEW.state IN ('stopping','stop_unknown','start_unknown','stopped')
  OR OLD.state IN ('stopping','stop_unknown','start_unknown'))
BEGIN ${WORKER_STATE} END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_mail AFTER INSERT ON main.messages
WHEN NEW.type IN ('worker_done','escalation') AND NEW.delivery_contract <> 'audit_only'
BEGIN
  ${blockedReports('m.id = NEW.id')}
  ${linkTerminalMail(`dispatch_id = ${MESSAGE_DISPATCH}`)}
END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_provenance AFTER INSERT ON main.message_dispatch_provenance
WHEN EXISTS (SELECT 1 FROM messages WHERE id = NEW.message_id AND type IN ('worker_done','escalation'))
BEGIN
  ${blockedReports('m.id = NEW.message_id')}
  ${linkTerminalMail('dispatch_id = NEW.dispatch_id')}
END;
CREATE TRIGGER IF NOT EXISTS worker_home_dispatch_remove AFTER DELETE ON dispatch_contexts
BEGIN
  DELETE FROM bot_home_dispatches WHERE dispatch_id=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS worker_home_report_remove AFTER DELETE ON worker_report_receipts
BEGIN
  UPDATE bot_home_events SET state='cancelled',body='' WHERE source='worker'
    AND source_key=OLD.event_id AND accepted_at IS NULL;
END;
CREATE TRIGGER IF NOT EXISTS worker_home_report_retired AFTER UPDATE OF handled_at ON worker_report_receipts
WHEN NEW.handled_at IS NOT NULL
BEGIN
  UPDATE bot_home_events SET state='cancelled',body='' WHERE source='worker'
    AND source_key=NEW.event_id AND accepted_at IS NULL;
END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_revised AFTER UPDATE OF subject,body,payload ON main.messages
WHEN NEW.subject IS NOT OLD.subject OR NEW.body IS NOT OLD.body OR NEW.payload IS NOT OLD.payload
BEGIN
  UPDATE worker_report_receipts SET version=version+1
    WHERE message_id=NEW.id AND received_at IS NULL AND handled_at IS NULL;
  UPDATE messages SET whole_offer_operation_id=NULL WHERE id=NEW.id AND whole_offer_operation_id IS NOT NULL
    AND EXISTS (SELECT 1 FROM worker_report_receipts WHERE message_id=NEW.id AND received_at IS NULL);
END;
CREATE TEMP TRIGGER IF NOT EXISTS worker_report_heartbeat AFTER UPDATE OF last_heartbeat_at ON main.dispatch_contexts
WHEN NEW.last_heartbeat_at IS NOT NULL AND NEW.status = 'dispatched'
BEGIN
  ${clearUnknown("dispatch_id = NEW.id AND reason = 'stale' AND last_evidence_at < unixepoch(NEW.last_heartbeat_at, 'subsec') * 1000", NOW)}
END;
CREATE TRIGGER IF NOT EXISTS worker_report_remove AFTER DELETE ON dispatch_contexts
BEGIN
  DELETE FROM worker_report_receipts WHERE dispatch_id = OLD.id;
  DELETE FROM worker_report_origins WHERE dispatch_id = OLD.id;
  DELETE FROM worker_failure_observations WHERE dispatch_id = OLD.id AND remote = 0;
END;
CREATE TRIGGER IF NOT EXISTS worker_report_remove_attachment AFTER DELETE ON remote_dispatch_attachments
BEGIN
  DELETE FROM worker_failure_observations WHERE dispatch_id = OLD.dispatch_id AND remote = 1;
END;
`
