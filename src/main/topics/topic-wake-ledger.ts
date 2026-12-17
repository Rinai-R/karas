import type Database from '../sqlite/sync-database'
import { TOPIC_WAKE_BUDGET, type TopicEventRecord } from '../../shared/topics/topic-schema'
import { integerColumn, mapEventRow, tableRows, type TopicEventRow } from './topic-store-rows'

/** Unread events a wake names before its trigger: the newest few, and how many there are in all. */
export type TopicUnreadHeadlines = {
  total: number
  latest: TopicEventRecord[]
}

/** What waking members costs a Topic, and what each member has been told. */
export class TopicWakeLedger {
  constructor(private readonly db: Database.Database) {}

  /** Takes one wake from the budget; at the limit the Topic pauses until the person posts. */
  reserve(topicId: string): boolean {
    const row = this.db
      .prepare('SELECT wakes_spent, wakes_paused FROM topics WHERE id = ?')
      .get(topicId)
    if (!row || integerColumn(row, 'wakes_paused') !== 0) {
      return false
    }
    if (integerColumn(row, 'wakes_spent') >= TOPIC_WAKE_BUDGET) {
      this.db.prepare('UPDATE topics SET wakes_paused = 1 WHERE id = ?').run(topicId)
      return false
    }
    this.db.prepare('UPDATE topics SET wakes_spent = wakes_spent + 1 WHERE id = ?').run(topicId)
    return true
  }

  /** A reserved wake that could not be delivered costs nothing. A pause another post set while
   *  this wake was in flight lifts with it, since the budget is no longer used up. */
  refund(topicId: string): void {
    this.db
      .prepare(
        `UPDATE topics SET
           wakes_spent = MAX(0, wakes_spent - 1),
           wakes_paused = CASE WHEN MAX(0, wakes_spent - 1) < ? THEN 0 ELSE wakes_paused END
         WHERE id = ?`
      )
      .run(TOPIC_WAKE_BUDGET, topicId)
  }

  markNotified(topicId: string, participantId: string, seq: number): void {
    this.db
      .prepare(
        `UPDATE topic_members SET last_notified_seq = MAX(last_notified_seq, ?)
         WHERE topic_id = ? AND participant_id = ?`
      )
      .run(seq, topicId, participantId)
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
