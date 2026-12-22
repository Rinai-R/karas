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
  type TopicMemberAddInput,
  type TopicMemberRecord,
  type TopicNotificationInput,
  type TopicPostInput,
  type TopicReadInput,
  type TopicRecord
} from '../../shared/topics/topic-schema'
import { OrchestrationError } from '../runtime/orchestration/orchestration-error'
import {
  integerColumn,
  mapEventRow,
  mapTopicRow,
  tableRow,
  tableRows,
  type TopicEventRow,
  type TopicRow
} from './topic-store-rows'
import { TopicViews } from './topic-views'
import { topicArchiveMarkdown } from './topic-archive'
import { queueTopicItemProgress, TopicItemProgress } from './topic-items-progress'
import { TopicWakeLedger } from './topic-wake-ledger'
import { clearPendingWakes, upsertTopicMember } from './topic-members'

/** A post as stored, and whether this call stored it or found an earlier attempt's. */
export type TopicPostOutcome = { event: TopicEventRecord; inserted: boolean }

function refused(code: 'forbidden' | 'invalid_argument' | 'not_found', message: string): never {
  throw new OrchestrationError(code, message, { effectsApplied: false })
}

export class TopicStore {
  private savepointSeq = 0

  /** Members' views of Topics: what they have not seen, open questions, a Topic at a glance. */
  readonly views: TopicViews
  readonly progress: TopicItemProgress
  readonly wakes: TopicWakeLedger

  constructor(private readonly db: Database.Database) {
    this.views = new TopicViews(db)
    this.progress = new TopicItemProgress(db)
    this.wakes = new TopicWakeLedger(db, this)
  }

  get scope(): object {
    return this.db
  }

  runInSavepoint<T>(fn: () => T): T {
    const name = `topic_sp_${++this.savepointSeq}`
    const nested = this.db.isTransaction
    this.db.exec(nested ? `SAVEPOINT ${name}` : 'BEGIN IMMEDIATE')
    try {
      const result = fn()
      this.db.exec(nested ? `RELEASE SAVEPOINT ${name}` : 'COMMIT')
      return result
    } catch (error) {
      this.db.exec(nested ? `ROLLBACK TO SAVEPOINT ${name}; RELEASE SAVEPOINT ${name}` : 'ROLLBACK')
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

  reserveItemCreation(topicId: string): string {
    return this.runInSavepoint(
      () => this.requireActiveTopic(topicId).itemUid ?? this.progress.reserveCreation(topicId)
    )
  }

  setItemUid(topicId: string, itemUid: string | undefined): TopicRecord {
    return this.runInSavepoint(() => {
      this.requireActiveTopic(topicId)
      this.db
        .prepare('UPDATE topics SET item_uid = ?, updated_at = ? WHERE id = ?')
        .run(itemUid ?? null, new Date().toISOString(), topicId)
      this.progress.clearCreation(topicId)
      return this.requireTopic(topicId)
    })
  }

  setNotificationMode(input: TopicNotificationInput): TopicMemberRecord {
    const { topicId, participantId, notificationMode } = input
    this.requireActiveTopic(topicId)
    this.requireMember(topicId, participantId)
    if (participantId === TOPIC_OWNER_PARTICIPANT_ID) {
      refused('invalid_argument', 'The owner never receives wake mail.')
    }
    return this.runInSavepoint(() => {
      this.db
        .prepare(
          'UPDATE topic_members SET notification_mode = ? WHERE topic_id = ? AND participant_id = ?'
        )
        .run(notificationMode, topicId, participantId)
      if (notificationMode === 'muted') {
        clearPendingWakes(this.db, topicId, participantId)
      }
      return this.requireMember(topicId, participantId)
    })
  }

  addMember(input: TopicMemberAddInput): TopicMemberRecord {
    this.requireActiveTopic(input.topicId)
    return this.runInSavepoint(() => {
      const existing = this.getMember(input.topicId, input.participantId)
      upsertTopicMember(this.db, input, existing)
      return this.requireMember(input.topicId, input.participantId)
    })
  }

  getMember(topicId: string, participantId: string): TopicMemberRecord | null {
    return this.views.getMember(topicId, participantId)
  }

  private requireMember(topicId: string, participantId: string): TopicMemberRecord {
    return (
      this.getMember(topicId, participantId) ??
      refused('forbidden', `${participantId} is not a member of this Topic.`)
    )
  }

  listMembers(topicId: string): TopicMemberRecord[] {
    return this.views.listMembers(topicId)
  }

  /** `author` is who the caller verifiably is; the person speaking refills the wake budget. A
   *  repeated `clientMessageId` from the same author answers with its stored post, uninserted. */
  postEvent(input: TopicPostInput, author: TopicAuthor): TopicPostOutcome {
    return this.runInSavepoint((): TopicPostOutcome => {
      this.requireActiveTopic(input.topicId)
      const member = this.requireMember(input.topicId, author.id)
      if (member.notificationMode === 'muted') {
        refused('forbidden', 'Muted Topic members can only read.')
      }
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
      this.views.assertSettlesOpenQuestion(input)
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
             mentions_json, artifacts_json, resolves_seq, client_message_id, created_at
           )
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`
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
          input.resolvesSeq ?? null,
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
      const event = mapEventRow(stored)
      queueTopicItemProgress(this.db, event)
      return { event, inserted: true }
    })
  }

  /** From the member's read position unless `sinceSeq` says otherwise; one page at a time. */
  readEvents(participantId: string, input: TopicReadInput): TopicEventRecord[] {
    const member = this.requireMember(input.topicId, participantId)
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
      this.advanceReadSeq(input.topicId, participantId, rows.at(-1)!.seq)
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
      const topic = this.requireActiveTopic(input.topicId)
      if (this.progress.hasPending(topic.id)) {
        refused(
          'invalid_argument',
          'Item changes are pending. Retry creation or sync before archiving.'
        )
      }
      const body = topicArchiveMarkdown(
        topic,
        this.listMembers(topic.id),
        this.views.archiveEvents(topic.id),
        input.summary
      )
      const { event } = this.postEvent(
        {
          topicId: input.topicId,
          kind: 'summary',
          digest: input.summary ?? 'Topic archived',
          body
        },
        author
      )
      this.db.prepare('DELETE FROM topic_pending_wakes WHERE topic_id = ?').run(topic.id)
      const now = new Date().toISOString()
      this.db
        .prepare("UPDATE topics SET status = 'archived', updated_at = ? WHERE id = ?")
        .run(now, input.topicId)
      return { topic: this.requireTopic(input.topicId), event }
    })
  }
}
