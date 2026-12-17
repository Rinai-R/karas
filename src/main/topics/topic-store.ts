import { randomUUID } from 'node:crypto'
import type Database from '../sqlite/sync-database'
import {
  TOPIC_OWNER_PARTICIPANT_ID,
  TOPIC_READ_DEFAULT_LIMIT,
  TOPIC_READ_MAX_LIMIT,
  type TopicArchiveInput,
  type TopicArchiveResult,
  type TopicAuthor,
  type TopicCreateInput,
  type TopicEventRecord,
  type TopicListInput,
  type TopicMemberAddInput,
  type TopicMemberRecord,
  type TopicPostInput,
  type TopicReadInput,
  type TopicRecord,
  type TopicSummary
} from '../../shared/topics/topic-schema'
import { OrchestrationError } from '../runtime/orchestration/orchestration-error'
import {
  integerColumn,
  mapEventRow,
  mapMemberRow,
  mapTopicRow,
  tableRow,
  tableRows,
  type TopicEventRow,
  type TopicMemberRow,
  type TopicRow,
  type TopicSummaryRow
} from './topic-store-rows'

/** A post as stored, and whether this call stored it or found an earlier attempt's. */
export type TopicPostOutcome = { event: TopicEventRecord; inserted: boolean }

function refused(code: 'forbidden' | 'invalid_argument' | 'not_found', message: string): never {
  throw new OrchestrationError(code, message, { effectsApplied: false })
}

export class TopicStore {
  private savepointSeq = 0

  constructor(private readonly db: Database.Database) {}

  /** The same database, for the wake ledger that writes beside this store. */
  get database(): Database.Database {
    return this.db
  }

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

  /** The person and the owning bot are members from the start; the bot is the one mentions wake. */
  createTopic(input: TopicCreateInput): TopicRecord {
    return this.runInSavepoint(() => {
      const id = `topic_${randomUUID()}`
      const now = new Date().toISOString()
      this.db
        .prepare(
          `INSERT INTO topics (id, owner_bot_id, title, item_uid, status, created_at, updated_at)
           VALUES (?, ?, ?, ?, 'active', ?, ?)`
        )
        .run(id, input.ownerBotId, input.title, input.itemUid ?? null, now, now)
      this.addMember({
        topicId: id,
        participantKind: 'human',
        hostId: 'local',
        participantId: TOPIC_OWNER_PARTICIPANT_ID
      })
      this.addMember({
        topicId: id,
        participantKind: 'bot',
        hostId: 'local',
        participantId: input.ownerBotId,
        wakeable: true
      })
      return this.requireTopic(id)
    })
  }

  getTopic(topicId: string): TopicRecord | null {
    const row = tableRow<TopicRow>(
      this.db.prepare('SELECT * FROM topics WHERE id = ?').get(topicId)
    )
    return row ? mapTopicRow(row) : null
  }

  private requireTopic(topicId: string): TopicRecord {
    return this.getTopic(topicId) ?? refused('not_found', `No Topic ${topicId} on this computer.`)
  }

  private requireActiveTopic(topicId: string): TopicRecord {
    const topic = this.requireTopic(topicId)
    return topic.status === 'archived'
      ? refused('forbidden', 'This Topic is archived; it takes no more posts or members.')
      : topic
  }

  addMember(input: TopicMemberAddInput): TopicMemberRecord {
    this.requireActiveTopic(input.topicId)
    // The person is always this computer's human and never woken; nothing can recast them.
    const owner = input.participantId === TOPIC_OWNER_PARTICIPANT_ID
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
        owner ? 'human' : input.participantKind,
        owner ? 'local' : input.hostId,
        input.participantId,
        input.roleLabel ?? null,
        input.wakeable === true && !owner ? 1 : 0,
        now
      )
    return this.getMember(input.topicId, input.participantId)!
  }

  getMember(topicId: string, participantId: string): TopicMemberRecord | null {
    const row = tableRow<TopicMemberRow>(
      this.db
        .prepare('SELECT * FROM topic_members WHERE topic_id = ? AND participant_id = ?')
        .get(topicId, participantId)
    )
    return row ? mapMemberRow(row) : null
  }

  private requireMember(topicId: string, participantId: string): TopicMemberRecord {
    return (
      this.getMember(topicId, participantId) ??
      refused('forbidden', `${participantId} is not a member of this Topic.`)
    )
  }

  listMembers(topicId: string): TopicMemberRecord[] {
    return tableRows<TopicMemberRow>(
      this.db
        .prepare(
          'SELECT * FROM topic_members WHERE topic_id = ? ORDER BY joined_at ASC, participant_id ASC'
        )
        .all(topicId)
    ).map(mapMemberRow)
  }

  /** `author` is who the caller verifiably is; the person speaking refills the wake budget. A
   *  repeated `clientMessageId` from the same author answers with its stored post, uninserted. */
  postEvent(input: TopicPostInput, author: TopicAuthor): TopicPostOutcome {
    return this.runInSavepoint((): TopicPostOutcome => {
      this.requireActiveTopic(input.topicId)
      this.requireMember(input.topicId, author.id)
      const existing = input.clientMessageId
        ? tableRow<TopicEventRow>(
            this.db
              .prepare('SELECT * FROM topic_events WHERE topic_id = ? AND client_message_id = ?')
              .get(input.topicId, input.clientMessageId)
          )
        : undefined
      if (existing) {
        return existing.author_id === author.id
          ? { event: mapEventRow(existing), inserted: false }
          : refused('forbidden', 'That client message id belongs to another author’s post.')
      }
      const mentions = [...new Set(input.mentions ?? [])]
      const members = new Map(this.listMembers(input.topicId).map((m) => [m.participantId, m]))
      const strangers = mentions.filter((id) => !members.has(id))
      if (strangers.length > 0) {
        refused('invalid_argument', `Not members of this Topic: ${strangers.join(', ')}.`)
      }
      // Workers escalate to bots and the person, never wake peer workers directly.
      if (
        author.kind === 'worker' &&
        mentions.some((id) => members.get(id)?.participantKind === 'worker')
      ) {
        refused('forbidden', 'Workers cannot @-mention other workers.')
      }
      const seq =
        integerColumn(
          this.db
            .prepare('SELECT COALESCE(MAX(seq), 0) AS max_seq FROM topic_events WHERE topic_id = ?')
            .get(input.topicId),
          'max_seq'
        ) + 1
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
          seq,
          author.kind,
          author.id,
          input.kind,
          input.digest,
          input.body,
          JSON.stringify(mentions),
          JSON.stringify(input.artifacts ?? []),
          input.clientMessageId ?? null,
          now
        )
      this.db
        .prepare(
          author.kind === 'human'
            ? 'UPDATE topics SET updated_at = ?, wakes_spent = 0, wakes_paused = 0 WHERE id = ?'
            : 'UPDATE topics SET updated_at = ? WHERE id = ?'
        )
        .run(now, input.topicId)
      // The author has seen everything up to its own post.
      this.advanceReadSeq(input.topicId, author.id, seq)
      const stored = tableRow<TopicEventRow>(
        this.db.prepare('SELECT * FROM topic_events WHERE id = ?').get(id)
      )!
      return { event: mapEventRow(stored), inserted: true }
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
    const participant = input.participantId ?? TOPIC_OWNER_PARTICIPANT_ID
    const rows = tableRows<TopicSummaryRow>(
      this.db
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
        .all(participant, ...params)
    )
    return rows.map((row) => ({
      ...mapTopicRow(row),
      latestSeq: row.latest_seq,
      unreadCount: row.unread_count
    }))
  }

  /** From the member's read position unless `sinceSeq` says otherwise; one page at a time. */
  readEvents(input: TopicReadInput): TopicEventRecord[] {
    const member = this.requireMember(input.topicId, input.participantId)
    const sinceSeq = input.sinceSeq ?? member.lastReadSeq
    const limit = Math.min(input.limit ?? TOPIC_READ_DEFAULT_LIMIT, TOPIC_READ_MAX_LIMIT)
    const rows = tableRows<TopicEventRow>(
      this.db
        .prepare(
          'SELECT * FROM topic_events WHERE topic_id = ? AND seq > ? ORDER BY seq ASC LIMIT ?'
        )
        .all(input.topicId, sinceSeq, limit)
    )
    if (rows.length > 0) {
      this.advanceReadSeq(input.topicId, input.participantId, rows.at(-1)!.seq)
    }
    return rows.map(mapEventRow)
  }

  private advanceReadSeq(topicId: string, participantId: string, seq: number): void {
    this.db
      .prepare(
        `UPDATE topic_members SET last_read_seq = MAX(last_read_seq, ?)
         WHERE topic_id = ? AND participant_id = ?`
      )
      .run(seq, topicId, participantId)
  }

  archiveTopic(input: TopicArchiveInput, author: TopicAuthor): TopicArchiveResult {
    return this.runInSavepoint((): TopicArchiveResult => {
      const { event } = this.postEvent(
        { topicId: input.topicId, kind: 'summary', digest: input.summary, body: input.summary },
        author
      )
      const now = new Date().toISOString()
      this.db
        .prepare("UPDATE topics SET status = 'archived', updated_at = ? WHERE id = ?")
        .run(now, input.topicId)
      return { topic: this.requireTopic(input.topicId), event }
    })
  }
}
