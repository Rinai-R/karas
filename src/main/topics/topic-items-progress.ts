import { randomUUID } from 'node:crypto'
import { ellipsizeCodeUnits } from '../../shared/text/surrogate-safe-text-slice'
import type { TopicEventRecord } from '../../shared/topics/topic-schema'
import type Database from '../sqlite/sync-database'

export const TOPIC_ITEM_PROGRESS_SQL = `
CREATE TABLE IF NOT EXISTS topic_item_creations (
  topic_id TEXT PRIMARY KEY REFERENCES topics(id) ON DELETE CASCADE,
  uid TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS topic_item_progress (
  topic_id TEXT NOT NULL,
  seq INTEGER NOT NULL,
  item_uid TEXT NOT NULL,
  text TEXT NOT NULL,
  after_event_id INTEGER,
  PRIMARY KEY (topic_id, seq),
  FOREIGN KEY (topic_id, seq) REFERENCES topic_events(topic_id, seq) ON DELETE CASCADE
);
CREATE TRIGGER IF NOT EXISTS topic_item_unlinked
AFTER UPDATE OF item_uid ON topics WHEN OLD.item_uid IS NOT NEW.item_uid
BEGIN
  DELETE FROM topic_item_progress WHERE topic_id = OLD.id;
END;
`

export function isTopicItemProgress(event: TopicEventRecord): boolean {
  return event.kind === 'artifact' || (event.kind === 'decision' && event.resolvesSeq !== undefined)
}

function compact(text: string, max: number): string {
  return ellipsizeCodeUnits(text.trim().replace(/\s+/g, ' '), max - 1)
}

function progressText(title: string, event: TopicEventRecord): string {
  const label = event.kind === 'artifact' ? 'Artifact' : `Decision on #${event.resolvesSeq}`
  const line = `Topic “${compact(title, 80)}” ${event.topicId.slice(-12)}#${event.seq} · ${label} — ${compact(event.digest, 200)}`
  if (!event.artifacts.length) {
    return line
  }
  const paths = event.artifacts.slice(0, 3).map((path) => compact(path, 96))
  const extra = event.artifacts.length - paths.length
  return `${line} · ${paths.join(', ')}${extra > 0 ? ` (+${extra})` : ''}`
}

/** Capture the destination in the post's savepoint. A later link never collects older posts. */
export function queueTopicItemProgress(db: Database.Database, event: TopicEventRecord): void {
  if (!isTopicItemProgress(event)) {
    return
  }
  const topic = db.prepare('SELECT item_uid, title FROM topics WHERE id = ?').get(event.topicId)
  if (!topic?.item_uid) {
    return
  }
  db.prepare(
    'INSERT INTO topic_item_progress (topic_id, seq, item_uid, text) VALUES (?, ?, ?, ?)'
  ).run(event.topicId, event.seq, topic.item_uid, progressText(String(topic.title), event))
}

export class TopicItemProgress {
  constructor(private readonly db: Database.Database) {}

  reserveCreation(topicId: string): string {
    this.db
      .prepare('INSERT OR IGNORE INTO topic_item_creations (topic_id, uid) VALUES (?, ?)')
      .run(topicId, randomUUID())
    return String(
      this.db.prepare('SELECT uid FROM topic_item_creations WHERE topic_id = ?').get(topicId)!.uid
    )
  }

  clearCreation(topicId: string): void {
    this.db.prepare('DELETE FROM topic_item_creations WHERE topic_id = ?').run(topicId)
  }

  hasPending(topicId: string): boolean {
    return !!this.db
      .prepare(`SELECT 1 FROM topic_item_creations WHERE topic_id = ?
      UNION ALL SELECT 1 FROM topic_item_progress WHERE topic_id = ? LIMIT 1`)
      .get(topicId, topicId)
  }

  pending(topicId: string, uid: string, through: number) {
    return this.db
      .prepare(`SELECT seq, text, after_event_id FROM topic_item_progress
      WHERE topic_id = ? AND item_uid = ? AND seq <= ? ORDER BY seq`)
      .all(topicId, uid, through)
      .map((row) => ({
        seq: Number(row.seq),
        text: String(row.text),
        after: row.after_event_id === null ? null : Number(row.after_event_id)
      }))
  }

  checkpoint(topicId: string, seq: number, after: number): boolean {
    return !!this.db
      .prepare(
        'UPDATE topic_item_progress SET after_event_id = ? WHERE topic_id = ? AND seq = ? AND after_event_id IS NULL'
      )
      .run(after, topicId, seq).changes
  }

  acknowledge(topicId: string, seq: number): void {
    this.db
      .prepare('DELETE FROM topic_item_progress WHERE topic_id = ? AND seq = ?')
      .run(topicId, seq)
  }
}
