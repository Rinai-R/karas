import { ellipsizeCodeUnits } from '../../shared/text/surrogate-safe-text-slice'
import type { TopicEventRecord, TopicRecord } from '../../shared/topics/topic-schema'
import type { BotItemsRemote } from '../bots/bot-items-ops'
import type { BotItemsHost } from '../bots/bot-items-runtime'
import { OrchestrationError } from '../runtime/orchestration/orchestration-error'
import type Database from '../sqlite/sync-database'

export const TOPIC_ITEM_PROGRESS_SQL = `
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

type ProgressStore = Pick<BotItemsRemote, 'get' | 'events' | 'comment'>

async function alreadyRecorded(
  items: ProgressStore,
  uid: string,
  owner: string,
  text: string,
  after: number,
  through: number
): Promise<boolean> {
  while (after < through) {
    const page = await items.events(uid, after, 50)
    if (
      page.some(
        ({ kind, actor, data }) =>
          kind === 'commented' &&
          actor.kind === 'bot' &&
          actor.botId === owner &&
          data.text === text
      )
    ) {
      return true
    }
    const last = page.at(-1)
    if (!last) {
      break
    }
    after = last.id
  }
  return false
}

export async function deliverTopicItemProgress(
  db: Database.Database,
  topic: TopicRecord,
  through: number,
  host: Pick<BotItemsHost, 'changed'> & { store(): ProgressStore }
): Promise<void> {
  const uid = topic.itemUid
  if (!uid) {
    return
  }
  const pending = db
    .prepare(
      `SELECT seq, text, after_event_id FROM topic_item_progress
     WHERE topic_id = ? AND item_uid = ? AND seq <= ? ORDER BY seq`
    )
    .all(topic.id, uid, through)
  if (!pending.length) {
    return
  }
  const items = host.store()
  for (const row of pending) {
    const item = await items.get(uid)
    if (!item || item.ownerBotId !== topic.ownerBotId) {
      throw new OrchestrationError('not_found', 'The linked Item is unavailable to this Topic.', {
        effectsApplied: true
      })
    }
    const seq = Number(row.seq)
    const text = String(row.text)
    // Keep the original checkpoint when retrying a write whose acknowledgement was lost.
    if (row.after_event_id === null) {
      const checkpoint = db
        .prepare('UPDATE topic_item_progress SET after_event_id = ? WHERE topic_id = ? AND seq = ?')
        .run(item.lastEventId, topic.id, seq)
      if (!checkpoint.changes) {
        return
      }
    }
    const recorded =
      row.after_event_id !== null &&
      (await alreadyRecorded(
        items,
        uid,
        topic.ownerBotId,
        text,
        Number(row.after_event_id),
        item.lastEventId
      ))
    if (!recorded) {
      // The owning chat records progress without mailing itself or answering an outstanding ask.
      await items.comment(uid, text, { kind: 'bot', botId: topic.ownerBotId, chatId: item.chatId })
    }
    db.prepare('DELETE FROM topic_item_progress WHERE topic_id = ? AND seq = ?').run(topic.id, seq)
    host.changed([item])
  }
}
