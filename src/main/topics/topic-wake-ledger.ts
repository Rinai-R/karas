import type Database from '../sqlite/sync-database'
import {
  TOPIC_WAKE_BUDGET,
  TOPIC_WAKE_UNREAD_LINES,
  type TopicMemberRecord,
  type TopicWakeOutcome,
  type TopicEventRecord,
  type TopicMemberTarget,
  type TopicWakeFailure
} from '../../shared/topics/topic-schema'
import { integerColumn, mapEventRow, tableRows, type TopicEventRow } from './topic-store-rows'
import type { TopicStore } from './topic-store'
import { topicWakeMail, type TopicWakeMail } from './topic-wake'

/** Unread events a wake names before its trigger: the newest few, and how many there are in all. */
export type TopicUnreadHeadlines = {
  total: number
  latest: TopicEventRecord[]
}

/** What waking members costs a Topic, and what each member has been told. */
export class TopicWakeLedger {
  constructor(
    private readonly db: Database.Database,
    private readonly store: TopicStore
  ) {}

  pendingWake(target: TopicMemberTarget) {
    const { topicId, participantId } = target
    const member = this.store.getMember(topicId, participantId)
    const seq = member?.pendingWake?.seq
    const event = seq && this.store.views.eventAt(topicId, seq)
    return member && event
      ? { member, event, firstSeq: this.firstPendingSeq(target, event.seq) }
      : null
  }

  prepareWake(
    member: TopicMemberRecord,
    firstSeq: number,
    event: TopicEventRecord
  ): TopicWakeOutcome | { current: TopicMemberRecord; reservation: number; mail: TopicWakeMail } {
    return this.store.runInSavepoint(() => {
      const { topicId, participantId } = member
      const topic = this.store.getTopic(topicId)
      if (topic?.status !== 'active') {
        return { participantId, woken: false, reason: 'archived' }
      }
      const current = this.store.getMember(topicId, participantId)
      if (
        !current?.wakeable ||
        current.hostId !== member.hostId ||
        current.participantKind !== member.participantKind
      ) {
        return { participantId, woken: false, reason: 'not-wakeable' }
      }
      if (current.notificationMode === 'muted') {
        return { participantId, woken: false, reason: 'muted' }
      }
      const reservation = this.reserve(topicId)
      if (reservation === null) {
        return { participantId, woken: false, reason: 'paused' }
      }
      const unread = this.unreadHeadlines(topicId, participantId, firstSeq, TOPIC_WAKE_UNREAD_LINES)
      const earlier = this.increment(topicId, firstSeq, event.seq)
      return {
        current,
        reservation,
        mail: topicWakeMail(topic, event, unread, earlier, member.hostId !== 'local')
      }
    })
  }

  settleWake(
    member: TopicMemberRecord,
    firstSeq: number,
    seq: number,
    reservation: number,
    result: boolean | TopicWakeFailure
  ): TopicWakeOutcome {
    return this.store.runInSavepoint((): TopicWakeOutcome => {
      const { topicId, participantId } = member
      const target = this.store.getMember(topicId, participantId)
      const sameTarget =
        target?.hostId === member.hostId && target.participantKind === member.participantKind
      if (result === true) {
        if (sameTarget) {
          this.markNotified(topicId, participantId, seq)
        }
        return { participantId, woken: true }
      }
      this.refund(topicId, reservation)
      const reason = result === 'offline' ? 'offline' : 'unreachable'
      if (
        sameTarget &&
        target.wakeable &&
        target.notificationMode !== 'muted' &&
        member.hostId !== 'local' &&
        this.store.getTopic(topicId)?.status === 'active'
      ) {
        this.defer(member, firstSeq, seq, reason)
        return { participantId, woken: false, reason, retryable: true }
      }
      return { participantId, woken: false, reason }
    })
  }

  /** Takes one wake from the budget; at the limit the Topic pauses until the person posts. */
  reserve(topicId: string): number | null {
    const row = this.db
      .prepare('SELECT wakes_spent, wakes_paused FROM topics WHERE id = ?')
      .get(topicId)
    if (!row || integerColumn(row, 'wakes_paused') !== 0) {
      return null
    }
    if (integerColumn(row, 'wakes_spent') >= TOPIC_WAKE_BUDGET) {
      this.db.prepare('UPDATE topics SET wakes_paused = 1 WHERE id = ?').run(topicId)
      return null
    }
    this.db.prepare('UPDATE topics SET wakes_spent = wakes_spent + 1 WHERE id = ?').run(topicId)
    return integerColumn(
      this.db.prepare('SELECT MAX(seq) AS seq FROM topic_events WHERE topic_id = ?').get(topicId),
      'seq'
    )
  }

  /** A reserved wake that could not be delivered costs nothing. A pause another post set while
   *  this wake was in flight lifts with it, since the budget is no longer used up. */
  refund(topicId: string, reservedAtSeq: number): void {
    this.db
      .prepare(
        `UPDATE topics SET
           wakes_spent = MAX(0, wakes_spent - 1),
           wakes_paused = CASE WHEN MAX(0, wakes_spent - 1) < ? THEN 0 ELSE wakes_paused END
         WHERE id = ? AND NOT EXISTS (
           SELECT 1 FROM topic_events WHERE topic_id = ? AND seq > ? AND author_kind = 'human'
         )`
      )
      .run(TOPIC_WAKE_BUDGET, topicId, topicId, reservedAtSeq)
  }

  increment(topicId: string, firstSeq: number, beforeSeq: number): TopicEventRecord[] {
    if (firstSeq === beforeSeq) {
      return []
    }
    return tableRows<TopicEventRow>(
      this.db
        .prepare(
          'SELECT * FROM topic_events WHERE topic_id = ? AND seq >= ? AND seq < ? ORDER BY seq'
        )
        .all(topicId, firstSeq, beforeSeq)
    ).map(mapEventRow)
  }

  defer(
    { topicId, participantId }: TopicMemberTarget,
    firstSeq: number,
    seq: number,
    reason: TopicWakeFailure
  ): void {
    this.db
      .prepare(`INSERT INTO topic_pending_wakes (topic_id, participant_id, first_seq, last_seq, reason)
      VALUES (?, ?, ?, ?, ?) ON CONFLICT(topic_id, participant_id, last_seq) DO UPDATE SET reason = excluded.reason`)
      .run(topicId, participantId, firstSeq, seq, reason)
  }

  firstPendingSeq({ topicId, participantId }: TopicMemberTarget, seq: number): number {
    return integerColumn(
      this.db
        .prepare(`SELECT first_seq FROM topic_pending_wakes
      WHERE topic_id = ? AND participant_id = ? AND last_seq = ?`)
        .get(topicId, participantId, seq),
      'first_seq'
    )
  }

  markNotified(topicId: string, participantId: string, seq: number): void {
    this.db
      .prepare(
        `UPDATE topic_members SET last_notified_seq = MAX(last_notified_seq, ?)
         WHERE topic_id = ? AND participant_id = ?`
      )
      .run(seq, topicId, participantId)
    this.db
      .prepare(
        'DELETE FROM topic_pending_wakes WHERE topic_id = ? AND participant_id = ? AND last_seq = ?'
      )
      .run(topicId, participantId, seq)
  }

  /** What a member has not read before `beforeSeq`: the newest `max` of them, oldest first. */
  unreadHeadlines(
    topicId: string,
    participantId: string,
    beforeSeq: number,
    max: number
  ): TopicUnreadHeadlines {
    const since = integerColumn(
      this.db
        .prepare(
          'SELECT last_read_seq FROM topic_members WHERE topic_id = ? AND participant_id = ?'
        )
        .get(topicId, participantId),
      'last_read_seq'
    )
    const total = integerColumn(
      this.db
        .prepare(
          'SELECT COUNT(*) AS total FROM topic_events WHERE topic_id = ? AND seq > ? AND seq < ?'
        )
        .get(topicId, since, beforeSeq),
      'total'
    )
    const rows = tableRows<TopicEventRow>(
      this.db
        .prepare(
          `SELECT * FROM topic_events WHERE topic_id = ? AND seq > ? AND seq < ?
           ORDER BY seq DESC LIMIT ?`
        )
        .all(topicId, since, beforeSeq, max)
    )
    return { total, latest: rows.toReversed().map(mapEventRow) }
  }
}
