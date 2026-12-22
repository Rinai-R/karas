import type Database from '../sqlite/sync-database'
import {
  TOPIC_OWNER_PARTICIPANT_ID,
  type TopicMemberAddInput,
  type TopicMemberRecord
} from '../../shared/topics/topic-schema'

export const TOPIC_MEMBERS_SQL = `SELECT m.*, w.last_seq AS pending_seq, w.reason AS pending_reason
  FROM topic_members m LEFT JOIN topic_pending_wakes w ON w.rowid = (
    SELECT rowid FROM topic_pending_wakes WHERE topic_id = m.topic_id AND participant_id = m.participant_id
    ORDER BY last_seq LIMIT 1
  )`

export function clearPendingWakes(
  db: Database.Database,
  topicId: string,
  participantId: string
): void {
  db.prepare('DELETE FROM topic_pending_wakes WHERE topic_id = ? AND participant_id = ?').run(
    topicId,
    participantId
  )
}

export function upsertTopicMember(
  db: Database.Database,
  input: TopicMemberAddInput,
  existing: TopicMemberRecord | null
): void {
  const { topicId, participantId } = input
  // Nothing can recast the person or turn their mentions into mail.
  const owner = participantId === TOPIC_OWNER_PARTICIPANT_ID
  const kind = owner ? 'human' : input.participantKind
  const hostId = owner ? 'local' : input.hostId
  const mode = owner
    ? 'mentions'
    : (input.notificationMode ?? existing?.notificationMode ?? 'mentions')
  const wakeable = !owner && input.wakeable === true
  if (
    existing?.pendingWake &&
    (mode === 'muted' ||
      !wakeable ||
      existing.hostId !== hostId ||
      existing.participantKind !== kind)
  ) {
    clearPendingWakes(db, topicId, participantId)
  }
  db.prepare(`INSERT INTO topic_members (
      topic_id, participant_kind, host_id, participant_id, role_label,
      wakeable, notification_mode, joined_at
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(topic_id, participant_id) DO UPDATE SET
      participant_kind = excluded.participant_kind,
      host_id = excluded.host_id,
      role_label = excluded.role_label,
      notification_mode = excluded.notification_mode,
      wakeable = excluded.wakeable`).run(
    topicId,
    kind,
    hostId,
    participantId,
    input.roleLabel ?? null,
    wakeable ? 1 : 0,
    mode,
    new Date().toISOString()
  )
}
