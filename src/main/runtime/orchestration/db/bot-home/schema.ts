export const OPEN = "state NOT IN ('settled','cancelled')"
export const BOT_HOME_EVENTS_SQL = `
  CREATE TABLE IF NOT EXISTS bot_home_events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT UNIQUE NOT NULL, bot_id TEXT NOT NULL, source TEXT NOT NULL, source_key TEXT NOT NULL,
    operation_id TEXT UNIQUE NOT NULL, message_id TEXT NOT NULL, body TEXT NOT NULL,
    digest TEXT NOT NULL, version INTEGER NOT NULL, state TEXT NOT NULL DEFAULT 'pending',
    attempt INTEGER NOT NULL DEFAULT 0, generation INTEGER, incarnation TEXT, handle TEXT,
    next_attempt_at INTEGER NOT NULL DEFAULT 0, accepted_at INTEGER, chat_fingerprint TEXT,
    failures INTEGER NOT NULL DEFAULT 0, paused INTEGER NOT NULL DEFAULT 0,
    UNIQUE(bot_id,source,source_key)
  );
  CREATE INDEX IF NOT EXISTS bot_home_due ON bot_home_events(next_attempt_at,bot_id,seq) WHERE ${OPEN};
  CREATE INDEX IF NOT EXISTS bot_home_pending ON bot_home_events(bot_id,seq) WHERE ${OPEN};
  CREATE TABLE IF NOT EXISTS bot_home_automation_replies (
    event_id TEXT PRIMARY KEY REFERENCES bot_home_events(id) ON DELETE CASCADE, reply TEXT NOT NULL
  );
  CREATE TRIGGER IF NOT EXISTS bot_home_resume_on_mail AFTER INSERT ON bot_home_events
  BEGIN
    UPDATE bot_home_events SET paused=0 WHERE bot_id=NEW.bot_id AND ${OPEN} AND paused=1;
  END;
`

export const INSERT_HOME_EVENT = `INSERT INTO bot_home_events
  (id,bot_id,source,source_key,operation_id,message_id,body,digest,version)
  VALUES(?,?,?,?,?,?,?,?,?)`
