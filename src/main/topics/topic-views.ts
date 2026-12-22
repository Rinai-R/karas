import type Database from '../sqlite/sync-database'
import type {
  TopicDigest,
  TopicEventRecord,
  TopicListInput,
  TopicMemberRecord,
  TopicOpenQuestion,
  TopicPostInput,
  TopicRecord,
  TopicStatusEntry,
  TopicSummary
} from '../../shared/topics/topic-schema'
import {
  integerColumn,
  mapEventRow,
  mapMemberRow,
  mapTopicRow,
  parseStringArray,
  tableRow,
  tableRows,
  type ArchiveRow,
  type HeadlineRow,
  type TopicEventRow,
  type TopicMemberRow,
  type TopicRow,
  type TopicSummaryRow
} from './topic-store-rows'
import { OrchestrationError } from '../runtime/orchestration/orchestration-error'
import { TOPIC_MEMBERS_SQL } from './topic-members'

function refused(message: string): never {
  throw new OrchestrationError('invalid_argument', message, { effectsApplied: false })
}

/** What members see of Topics, read from the records alone; nothing here writes but `markAnnounced`. */
export class TopicViews {
  constructor(private readonly db: Database.Database) {}

  private requireTopic(topicId: string): void {
    if (!this.db.prepare('SELECT 1 FROM topics WHERE id = ?').get(topicId)) {
      throw new OrchestrationError('not_found', `No Topic ${topicId} on this computer.`, {
        effectsApplied: false
      })
    }
  }

  getMember(topicId: string, participantId: string): TopicMemberRecord | null {
    const row = tableRow<TopicMemberRow>(
      this.db
        .prepare(`${TOPIC_MEMBERS_SQL} WHERE m.topic_id = ? AND m.participant_id = ?`)
        .get(topicId, participantId)
    )
    return row ? mapMemberRow(row) : null
  }

  mentionedMembers(topicId: string, ids: readonly string[]) {
    return ids.map((id) => this.getMember(topicId, id))
  }

  listMembers(topicId: string): TopicMemberRecord[] {
    return tableRows<TopicMemberRow>(
      this.db
        .prepare(
          `${TOPIC_MEMBERS_SQL} WHERE m.topic_id = ? ORDER BY m.joined_at ASC, m.participant_id ASC`
        )
        .all(topicId)
    ).map(mapMemberRow)
  }

  eventAt(topicId: string, seq: number): TopicEventRecord | null {
    const row = tableRow<TopicEventRow>(
      this.db.prepare('SELECT * FROM topic_events WHERE topic_id = ? AND seq = ?').get(topicId, seq)
    )
    return row ? mapEventRow(row) : null
  }

  /** The Topics a participant is in, unarchived first, with everything they have not seen. */
  topicsOf(participantId: string): TopicRecord[] {
    return tableRows<TopicRow>(
      this.db
        .prepare(
          `SELECT t.* FROM topics t
           INNER JOIN topic_members m ON m.topic_id = t.id AND m.participant_id = ?
           ORDER BY t.status ASC, t.updated_at DESC, t.id ASC`
        )
        .all(participantId)
    ).map(mapTopicRow)
  }

  /** Posts by others a member has neither read, been woken for, nor been told of. */
  private unseenEvents(topicId: string, member: TopicMemberRecord) {
    const seen = Math.max(member.lastReadSeq, member.lastNotifiedSeq, member.announcedSeq)
    return tableRows<HeadlineRow>(
      this.db
        .prepare(
          `SELECT seq, kind, author_id, digest, resolves_seq, mentions_json FROM topic_events
           WHERE topic_id = ? AND seq > ? AND author_id != ?
           ORDER BY seq ASC`
        )
        .all(topicId, seen, member.participantId)
    ).map((row) => ({
      seq: row.seq,
      kind: row.kind,
      authorId: row.author_id,
      digest: row.digest,
      ...(row.resolves_seq !== null && { resolvesSeq: row.resolves_seq }),
      mentions: parseStringArray(row.mentions_json)
    }))
  }

  statusDeltas(participantId: string) {
    return this.topicsOf(participantId).flatMap((topic) => {
      if (topic.status !== 'active') {
        return []
      }
      const member = this.getMember(topic.id, participantId)
      if (!member || member.notificationMode === 'muted' || member.hostId !== 'local') {
        return []
      }
      return [{ topic, member, unseen: this.unseenEvents(topic.id, member) }]
    })
  }

  /** A member has been told of everything up to `seq`, short of reading it. */
  markAnnounced(topicId: string, participantId: string, seq: number): void {
    this.db
      .prepare(
        `UPDATE topic_members SET announced_seq = MAX(announced_seq, ?)
         WHERE topic_id = ? AND participant_id = ?`
      )
      .run(seq, topicId, participantId)
  }

  /** What a member has not seen of each of its active Topics. */
  statusOf(participantId: string): TopicStatusEntry[] {
    return this.topicsOf(participantId)
      .filter((topic) => topic.status === 'active')
      .map((topic) => {
        const member = this.getMember(topic.id, participantId)!
        const unread = this.unreadEvents(topic.id, member)
        return {
          topicId: topic.id,
          title: topic.title,
          status: topic.status,
          latestSeq: this.latestSeq(topic.id),
          unreadCount: unread.length,
          unreadMentions: unread.filter((event) => event.mentions.includes(participantId)).length,
          newDecisions: unread
            .filter((event) => event.kind === 'decision')
            .map(({ seq, digest }) => ({ seq, digest })),
          openQuestions: this.openQuestions(topic.id, participantId)
        }
      })
  }

  private unreadEvents(topicId: string, member: TopicMemberRecord): TopicEventRecord[] {
    return tableRows<TopicEventRow>(
      this.db
        .prepare(
          `SELECT * FROM topic_events WHERE topic_id = ? AND seq > ? AND author_id != ?
           ORDER BY seq ASC`
        )
        .all(topicId, member.lastReadSeq, member.participantId)
    ).map(mapEventRow)
  }

  private latestSeq(topicId: string): number {
    return integerColumn(
      this.db
        .prepare('SELECT COALESCE(MAX(seq), 0) AS max_seq FROM topic_events WHERE topic_id = ?')
        .get(topicId),
      'max_seq'
    )
  }

  /** Questions no decision has settled, oldest first; `asksYou` when they mention `viewerId`. */
  openQuestions(topicId: string, viewerId: string): TopicOpenQuestion[] {
    return tableRows<TopicEventRow>(
      this.db
        .prepare(
          `SELECT q.* FROM topic_events q
           WHERE q.topic_id = ? AND q.kind = 'question'
             AND NOT EXISTS (
               SELECT 1 FROM topic_events d WHERE d.topic_id = q.topic_id AND d.resolves_seq = q.seq
             )
           ORDER BY q.seq ASC`
        )
        .all(topicId)
    )
      .map(mapEventRow)
      .map((event) => ({
        seq: event.seq,
        authorId: event.authorId,
        digest: event.digest,
        asksYou: event.mentions.includes(viewerId)
      }))
  }

  archiveEvents(topicId: string) {
    return tableRows<ArchiveRow>(
      this.db
        .prepare(
          `SELECT seq, kind, digest, resolves_seq, artifacts_json FROM topic_events WHERE topic_id = ?
       AND (kind IN ('question', 'artifact') OR resolves_seq IS NOT NULL OR artifacts_json != '[]')
       ORDER BY seq`
        )
        .all(topicId)
    ).map((row) => ({
      seq: row.seq,
      kind: row.kind,
      digest: row.digest,
      ...(row.resolves_seq !== null && { resolvesSeq: row.resolves_seq }),
      artifacts: parseStringArray(row.artifacts_json)
    }))
  }

  /** One Topic at a glance from its records alone; who waits on the person is the caller's to add. */
  digestOf(topicId: string, viewerId: string): Omit<TopicDigest, 'waitingOnYou'> {
    this.requireTopic(topicId)
    const events = tableRows<TopicEventRow>(
      this.db
        .prepare(
          `SELECT * FROM topic_events WHERE topic_id = ? AND kind IN ('decision', 'artifact')
           ORDER BY seq ASC`
        )
        .all(topicId)
    ).map(mapEventRow)
    const lastPost = new Map(
      this.db
        .prepare(
          'SELECT author_id, MAX(seq) AS last_seq FROM topic_events WHERE topic_id = ? GROUP BY author_id'
        )
        .all(topicId)
        .map((row) => [String(Reflect.get(row ?? {}, 'author_id')), integerColumn(row, 'last_seq')])
    )
    return {
      topicId,
      openQuestions: this.openQuestions(topicId, viewerId),
      decisions: events
        .filter((event) => event.kind === 'decision')
        .map(({ seq, digest, resolvesSeq }) => ({
          seq,
          digest,
          ...(resolvesSeq !== undefined ? { resolvesSeq } : {})
        })),
      artifacts: events
        .filter((event) => event.kind === 'artifact')
        .flatMap(({ seq, authorId, artifacts }) =>
          artifacts.map((path) => ({ seq, authorId, path }))
        ),
      members: this.listMembers(topicId).map((member) => ({
        participantId: member.participantId,
        participantKind: member.participantKind,
        hostId: member.hostId,
        lastPostSeq: lastPost.get(member.participantId) ?? 0,
        lastReadSeq: member.lastReadSeq
      }))
    }
  }

  listTopics(participantId: string, input: TopicListInput = {}): TopicSummary[] {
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
        .all(participantId, ...params)
    )
    return rows.map((row) => ({
      ...mapTopicRow(row),
      latestSeq: row.latest_seq,
      unreadCount: row.unread_count
    }))
  }

  /** Only a decision settles a question, and only one of this Topic's questions not yet settled. */
  assertSettlesOpenQuestion(input: TopicPostInput): void {
    if (input.resolvesSeq === undefined) {
      return
    }
    if (input.kind !== 'decision') {
      refused('Only a decision can name the question it settles.')
    }
    const question = this.eventAt(input.topicId, input.resolvesSeq)
    if (question?.kind !== 'question') {
      refused(`#${input.resolvesSeq} is not a question in this Topic.`)
    }
    const settled = this.db
      .prepare('SELECT 1 FROM topic_events WHERE topic_id = ? AND resolves_seq = ? LIMIT 1')
      .get(input.topicId, input.resolvesSeq)
    if (settled) {
      refused(`Question #${input.resolvesSeq} is already decided.`)
    }
  }
}
