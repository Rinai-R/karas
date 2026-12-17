import type Database from '../../../../sqlite/sync-database'
import { TOPIC_OWNER_PARTICIPANT_ID } from '../../../../../shared/topics/topic-schema'

/** Creates the Topic tables, then brings tables an earlier build made up to date: the wake budget
 *  columns, and the person and the owning bot as members of every Topic, which posting requires. */
export function createTopicTables(db: Database.Database): void {
  db.exec(CREATE_TOPIC_TABLES_SQL)
  const columns = new Set(
    db
      .prepare('SELECT name FROM pragma_table_info(?)')
      .all('topics')
      .map((row) => String(Reflect.get(row ?? {}, 'name')))
  )
  for (const column of ['wakes_spent', 'wakes_paused']) {
    if (!columns.has(column)) {
      db.exec(`ALTER TABLE topics ADD COLUMN ${column} INTEGER NOT NULL DEFAULT 0`)
    }
  }
  db.prepare(
    `INSERT OR IGNORE INTO topic_members (topic_id, participant_kind, host_id, participant_id, wakeable)
     SELECT id, 'human', 'local', ?, 0 FROM topics`
  ).run(TOPIC_OWNER_PARTICIPANT_ID)
  db.exec(`
    INSERT OR IGNORE INTO topic_members (topic_id, participant_kind, host_id, participant_id, wakeable)
    SELECT id, 'bot', 'local', owner_bot_id, 1 FROM topics WHERE owner_bot_id != ''
  `)
}

export const CREATE_TOPIC_TABLES_SQL = `
CREATE TABLE IF NOT EXISTS topics (
  id                     TEXT PRIMARY KEY,
  owner_bot_id           TEXT NOT NULL,
  title                  TEXT NOT NULL,
  item_uid               TEXT,
  status                 TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active', 'archived')),
  wakes_spent            INTEGER NOT NULL DEFAULT 0,
  wakes_paused           INTEGER NOT NULL DEFAULT 0,
  created_at             TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at             TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_topics_owner_status
  ON topics(owner_bot_id, status);

CREATE TABLE IF NOT EXISTS topic_members (
  topic_id               TEXT NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
  participant_kind       TEXT NOT NULL CHECK(participant_kind IN ('human', 'bot', 'worker')),
  host_id                TEXT NOT NULL,
  participant_id         TEXT NOT NULL,
  role_label             TEXT,
  wakeable               INTEGER NOT NULL DEFAULT 0,
  last_read_seq          INTEGER NOT NULL DEFAULT 0,
  last_notified_seq      INTEGER NOT NULL DEFAULT 0,
  joined_at              TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (topic_id, participant_id)
);
CREATE INDEX IF NOT EXISTS idx_topic_members_participant
  ON topic_members(participant_id);

CREATE TABLE IF NOT EXISTS topic_events (
  id                     TEXT PRIMARY KEY,
  topic_id               TEXT NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
  seq                    INTEGER NOT NULL,
  author_kind            TEXT NOT NULL CHECK(author_kind IN ('human', 'bot', 'worker')),
  author_id              TEXT NOT NULL,
  kind                   TEXT NOT NULL CHECK(kind IN ('note', 'artifact', 'question', 'decision', 'summary')),
  digest                 TEXT NOT NULL,
  body                   TEXT NOT NULL,
  mentions_json          TEXT NOT NULL DEFAULT '[]',
  artifacts_json         TEXT NOT NULL DEFAULT '[]',
  client_message_id      TEXT,
  created_at             TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE(topic_id, seq),
  UNIQUE(topic_id, client_message_id)
);
CREATE INDEX IF NOT EXISTS idx_topic_events_topic_seq
  ON topic_events(topic_id, seq);
`
