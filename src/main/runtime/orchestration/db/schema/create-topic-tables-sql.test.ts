import { afterEach, beforeEach, expect, it } from 'vitest'
import Database from '../../../../sqlite/sync-database'
import { TopicStore } from '../../../../topics/topic-store'
import { createTopicTables } from './create-topic-tables-sql'

let db: Database.Database

beforeEach(() => {
  db = new Database(':memory:')
  db.exec('PRAGMA foreign_keys = ON;')
})

afterEach(() => {
  db.close()
})

/** The Topic tables as the build before the wake budget made them, holding one Topic. */
function seedEarlierBuild(): void {
  db.exec(`
    CREATE TABLE topics (
      id TEXT PRIMARY KEY, owner_bot_id TEXT NOT NULL, title TEXT NOT NULL, item_uid TEXT,
      status TEXT NOT NULL DEFAULT 'active', created_at TEXT NOT NULL DEFAULT (datetime('now')),
      updated_at TEXT NOT NULL DEFAULT (datetime('now'))
    );
    CREATE TABLE topic_members (
      topic_id TEXT NOT NULL REFERENCES topics(id) ON DELETE CASCADE, participant_kind TEXT NOT NULL,
      host_id TEXT NOT NULL, participant_id TEXT NOT NULL, role_label TEXT,
      wakeable INTEGER NOT NULL DEFAULT 0, last_read_seq INTEGER NOT NULL DEFAULT 0,
      last_notified_seq INTEGER NOT NULL DEFAULT 0, joined_at TEXT NOT NULL DEFAULT (datetime('now')),
      PRIMARY KEY (topic_id, participant_id)
    );
    INSERT INTO topics (id, owner_bot_id, title) VALUES ('topic_old', 'bot-lead', 'Old');
  `)
}

it('upgrades an earlier build’s Topics so their owner bot and the person can post', () => {
  seedEarlierBuild()
  createTopicTables(db)
  createTopicTables(db)

  const store = new TopicStore(db)
  expect(store.getTopic('topic_old')).toMatchObject({ wakesSpent: 0, wakesPaused: false })
  expect(store.getMember('topic_old', 'bot-lead')).toMatchObject({
    participantKind: 'bot',
    wakeable: true,
    notificationMode: 'mentions'
  })
  expect(store.getMember('topic_old', 'human:owner')).toMatchObject({
    participantKind: 'human',
    wakeable: false
  })
  const post = { topicId: 'topic_old', kind: 'note' as const, digest: 'still here', body: '' }
  expect(store.postEvent(post, { kind: 'bot', id: 'bot-lead' }).inserted).toBe(true)
  expect(store.postEvent(post, { kind: 'human', id: 'human:owner' }).inserted).toBe(true)
  store.setNotificationMode({
    topicId: 'topic_old',
    participantId: 'bot-lead',
    notificationMode: 'muted'
  })
  createTopicTables(db)
  expect(store.getMember('topic_old', 'bot-lead')?.notificationMode).toBe('muted')
})
