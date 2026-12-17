import { randomUUID } from 'node:crypto'
import type Database from '../sqlite/sync-database'
import type {
  TopicArchiveInput,
  TopicCreateInput,
  TopicEventRecord,
  TopicListInput,
  TopicMemberAddInput,
  TopicMemberRecord,
  TopicParticipantKind,
  TopicPostInput,
  TopicReadInput,
  TopicRecord,
  TopicSummary
} from '../../shared/topics/topic-schema'
import {
  mapEventRow,
  mapMemberRow,
  mapTopicRow,
  type TopicEventRow,
  type TopicMemberRow,
  type TopicRow,
  type TopicSummaryRow
} from './topic-store-rows'

export type TopicArchiveResult = {
  topic: TopicRecord
  event: TopicEventRecord
}

export class TopicStore {
  private savepointSeq = 0

  constructor(private readonly db: Database.Database) {}

  private runInSavepoint<T>(fn: () => T): T {
    const name = `topic_sp_${++this.savepointSeq}`
    this.db.exec(`SAVEPOINT ${name}`)
    try {
      const result = fn()
      this.db.exec(`RELEASE SAVEPOINT ${name}`)
      return result
    } catch (error) {
      this.db.exec(`ROLLBACK TO SAVEPOINT ${name}`)
      this.db.exec(`RELEASE SAVEPOINT ${name}`)
      throw error
    }
  }

  createTopic(input: TopicCreateInput): TopicRecord {
    const id = `topic_${randomUUID()}`
    const now = new Date().toISOString()
    this.db
      .prepare(
        `INSERT INTO topics (id, owner_bot_id, title, item_uid, status, created_at, updated_at)
         VALUES (?, ?, ?, ?, 'active', ?, ?)`
      )
      .run(id, input.ownerBotId, input.title, input.itemUid ?? null, now, now)

    const row = this.db.prepare('SELECT * FROM topics WHERE id = ?').get(id) as unknown as TopicRow
    return mapTopicRow(row)
  }

  getTopic(topicId: string): TopicRecord | null {
    const row = this.db.prepare('SELECT * FROM topics WHERE id = ?').get(topicId) as unknown as
      | TopicRow
      | undefined
    return row ? mapTopicRow(row) : null
  }

  addMember(input: TopicMemberAddInput): TopicMemberRecord {
    const now = new Date().toISOString()
    this.db
      .prepare(
        `INSERT INTO topic_members (
           topic_id, participant_kind, host_id, participant_id, role_label,
           wakeable, last_read_seq, last_notified_seq, joined_at
         )
         VALUES (?, ?, ?, ?, ?, ?, 0, 0, ?)
         ON CONFLICT(topic_id, participant_id) DO UPDATE SET
           participant_kind = excluded.participant_kind,
           host_id = excluded.host_id,
           role_label = excluded.role_label,
           wakeable = excluded.wakeable`
      )
      .run(
        input.topicId,
        input.participantKind,
        input.hostId,
        input.participantId,
        input.roleLabel ?? null,
        input.wakeable ? 1 : 0,
        now
      )

    const row = this.db
      .prepare('SELECT * FROM topic_members WHERE topic_id = ? AND participant_id = ?')
      .get(input.topicId, input.participantId) as unknown as TopicMemberRow
    return mapMemberRow(row)
  }

  listMembers(topicId: string): TopicMemberRecord[] {
    const rows = this.db
      .prepare(
        'SELECT * FROM topic_members WHERE topic_id = ? ORDER BY joined_at ASC, participant_id ASC'
      )
      .all(topicId) as unknown as TopicMemberRow[]
    return rows.map(mapMemberRow)
  }

  postEvent(input: TopicPostInput): TopicEventRecord {
    const mentions = input.mentions ?? []
    const artifacts = input.artifacts ?? []

    // Workers may only escalate to bots/humans, never wake peer workers directly.
    if (input.authorKind === 'worker' && mentions.length > 0) {
      const placeholders = mentions.map(() => '?').join(', ')
      const mentionedWorker = this.db
        .prepare(
          `SELECT participant_id FROM topic_members
           WHERE topic_id = ? AND participant_kind = 'worker' AND participant_id IN (${placeholders})
           LIMIT 1`
        )
        .get(input.topicId, ...mentions) as { participant_id: string } | undefined
      if (mentionedWorker) {
        throw new Error('Workers cannot @-mention other workers')
      }
    }

    return this.runInSavepoint((): TopicEventRecord => {
      if (input.clientMessageId) {
        const existing = this.db
          .prepare('SELECT * FROM topic_events WHERE topic_id = ? AND client_message_id = ?')
          .get(input.topicId, input.clientMessageId) as TopicEventRow | undefined
        if (existing) {
          return mapEventRow(existing)
        }
      }

      const seqRow = this.db
        .prepare(
          'SELECT COALESCE(MAX(seq), 0) + 1 AS next_seq FROM topic_events WHERE topic_id = ?'
        )
        .get(input.topicId) as { next_seq: number }

      const id = `tev_${randomUUID()}`
      const now = new Date().toISOString()
      this.db
        .prepare(
          `INSERT INTO topic_events (
             id, topic_id, seq, author_kind, author_id, kind, digest, body,
             mentions_json, artifacts_json, client_message_id, created_at
           )
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`
        )
        .run(
          id,
          input.topicId,
          seqRow.next_seq,
          input.authorKind,
          input.authorId,
          input.kind,
          input.digest,
          input.body,
          JSON.stringify(mentions),
          JSON.stringify(artifacts),
          input.clientMessageId ?? null,
          now
        )

      this.db.prepare('UPDATE topics SET updated_at = ? WHERE id = ?').run(now, input.topicId)

      const inserted = this.db
        .prepare('SELECT * FROM topic_events WHERE id = ?')
        .get(id) as unknown as TopicEventRow
      return mapEventRow(inserted)
    })
  }

  listTopics(input: TopicListInput = {}): TopicSummary[] {
    const conditions: string[] = []
    const params: string[] = []

    if (input.ownerBotId) {
      conditions.push('t.owner_bot_id = ?')
      params.push(input.ownerBotId)
    }
    if (input.status) {
      conditions.push('t.status = ?')
      params.push(input.status)
    }

    const whereClause = conditions.length > 0 ? `WHERE ${conditions.join(' AND ')}` : ''

    if (input.participantId) {
      const rows = this.db
        .prepare(
          `SELECT
             t.*,
             COALESCE((SELECT MAX(e.seq) FROM topic_events e WHERE e.topic_id = t.id), 0) AS latest_seq,
             (SELECT COUNT(*) FROM topic_events e WHERE e.topic_id = t.id AND e.seq > m.last_read_seq) AS unread_count
           FROM topics t
           INNER JOIN topic_members m
             ON m.topic_id = t.id AND m.participant_id = ?
           ${whereClause}
           ORDER BY t.updated_at DESC, t.id ASC`
        )
        .all(input.participantId, ...params) as unknown as TopicSummaryRow[]

      return rows.map((row) => ({
        ...mapTopicRow(row),
        latestSeq: row.latest_seq,
        unreadCount: row.unread_count
      }))
    }

    const rows = this.db
      .prepare(
        `SELECT
           t.*,
           COALESCE((SELECT MAX(e.seq) FROM topic_events e WHERE e.topic_id = t.id), 0) AS latest_seq,
           0 AS unread_count
         FROM topics t
         ${whereClause}
         ORDER BY t.updated_at DESC, t.id ASC`
      )
      .all(...params) as unknown as TopicSummaryRow[]

    return rows.map((row) => ({
      ...mapTopicRow(row),
      latestSeq: row.latest_seq,
      unreadCount: row.unread_count
    }))
  }

  readEvents(input: TopicReadInput): TopicEventRecord[] {
    const sinceSeq = input.sinceSeq ?? 0
    const sql =
      input.limit !== undefined
        ? 'SELECT * FROM topic_events WHERE topic_id = ? AND seq > ? ORDER BY seq ASC LIMIT ?'
        : 'SELECT * FROM topic_events WHERE topic_id = ? AND seq > ? ORDER BY seq ASC'

    const rows = (input.limit !== undefined
      ? this.db.prepare(sql).all(input.topicId, sinceSeq, input.limit)
      : this.db.prepare(sql).all(input.topicId, sinceSeq)) as unknown as TopicEventRow[]

    if (rows.length > 0) {
      const maxSeq = rows.at(-1)!.seq
      this.db
        .prepare(
          `UPDATE topic_members
           SET last_read_seq = CASE WHEN last_read_seq < ? THEN ? ELSE last_read_seq END
           WHERE topic_id = ? AND participant_id = ?`
        )
        .run(maxSeq, maxSeq, input.topicId, input.participantId)
    }

    return rows.map(mapEventRow)
  }

  getUnreadCount(topicId: string, participantId: string): number {
    const row = this.db
      .prepare(
        `SELECT COUNT(*) AS unread_count
         FROM topic_events e
         INNER JOIN topic_members m
           ON m.topic_id = e.topic_id AND m.participant_id = ?
         WHERE e.topic_id = ? AND e.seq > m.last_read_seq`
      )
      .get(participantId, topicId) as { unread_count: number } | undefined
    return row?.unread_count ?? 0
  }

  archiveTopic(input: TopicArchiveInput): TopicArchiveResult {
    return this.runInSavepoint((): TopicArchiveResult => {
      const member = this.db
        .prepare(
          'SELECT participant_kind FROM topic_members WHERE topic_id = ? AND participant_id = ?'
        )
        .get(input.topicId, input.authorId) as
        | { participant_kind: TopicParticipantKind }
        | undefined

      const event = this.postEvent({
        topicId: input.topicId,
        authorKind: member?.participant_kind ?? 'bot',
        authorId: input.authorId,
        kind: 'summary',
        digest: input.summary,
        body: input.summary
      })

      const now = new Date().toISOString()
      this.db
        .prepare("UPDATE topics SET status = 'archived', updated_at = ? WHERE id = ?")
        .run(now, input.topicId)

      const topicRow = this.db
        .prepare('SELECT * FROM topics WHERE id = ?')
        .get(input.topicId) as unknown as TopicRow

      return {
        topic: mapTopicRow(topicRow),
        event
      }
    })
  }
}
