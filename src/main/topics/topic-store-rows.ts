import type {
  TopicEventKind,
  TopicEventRecord,
  TopicMemberRecord,
  TopicParticipantKind,
  TopicRecord,
  TopicStatus
} from '../../shared/topics/topic-schema'

export type TopicRow = {
  id: string
  owner_bot_id: string
  title: string
  item_uid: string | null
  status: TopicStatus
  wakes_spent: number
  wakes_paused: number
  created_at: string
  updated_at: string
}

export type TopicMemberRow = {
  topic_id: string
  participant_kind: TopicParticipantKind
  host_id: string
  participant_id: string
  role_label: string | null
  wakeable: number
  notification_mode: NonNullable<TopicMemberRecord['notificationMode']>
  pending_seq?: number | null
  pending_reason?: 'offline' | 'unreachable' | null
  last_read_seq: number
  last_notified_seq: number
  announced_seq: number
  joined_at: string
}

export type TopicEventRow = {
  id: string
  topic_id: string
  seq: number
  author_kind: TopicParticipantKind
  author_id: string
  kind: TopicEventKind
  digest: string
  body: string
  mentions_json: string
  artifacts_json: string
  resolves_seq: number | null
  client_message_id: string | null
  created_at: string
}

export type TopicSummaryRow = {
  latest_seq: number
  unread_count: number
} & TopicRow

export type ArchiveRow = Pick<
  TopicEventRow,
  'seq' | 'kind' | 'digest' | 'resolves_seq' | 'artifacts_json'
>
export type HeadlineRow = Pick<
  TopicEventRow,
  'seq' | 'kind' | 'author_id' | 'digest' | 'resolves_seq' | 'mentions_json'
>
type TableRow =
  | TopicRow
  | TopicMemberRow
  | TopicEventRow
  | TopicSummaryRow
  | ArchiveRow
  | HeadlineRow

export function tableRow<T extends TableRow>(row: unknown): T | undefined {
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: callers select the columns of the matching table or named projection.
  return row as T | undefined
}

export function tableRows<T extends TableRow>(rows: unknown[]): T[] {
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: as tableRow, for each row of the result.
  return rows as T[]
}

/** One integer column of a row, or 0 when the row or column is absent. */
export function integerColumn(row: unknown, column: string): number {
  if (row === null || typeof row !== 'object' || !(column in row)) {
    return 0
  }
  const value: unknown = Reflect.get(row, column)
  return typeof value === 'number' ? value : typeof value === 'bigint' ? Number(value) : 0
}

export function mapTopicRow(row: TopicRow): TopicRecord {
  return {
    id: row.id,
    ownerBotId: row.owner_bot_id,
    title: row.title,
    ...(row.item_uid !== null ? { itemUid: row.item_uid } : {}),
    status: row.status,
    wakesSpent: row.wakes_spent,
    wakesPaused: row.wakes_paused !== 0,
    createdAt: row.created_at,
    updatedAt: row.updated_at
  }
}

export function mapMemberRow(row: TopicMemberRow): TopicMemberRecord {
  return {
    topicId: row.topic_id,
    participantKind: row.participant_kind,
    hostId: row.host_id,
    participantId: row.participant_id,
    ...(row.role_label !== null ? { roleLabel: row.role_label } : {}),
    wakeable: row.wakeable !== 0,
    notificationMode: row.notification_mode,
    ...(row.pending_seq && row.pending_reason
      ? { pendingWake: { seq: row.pending_seq, reason: row.pending_reason } }
      : {}),
    lastReadSeq: row.last_read_seq,
    lastNotifiedSeq: row.last_notified_seq,
    announcedSeq: row.announced_seq,
    joinedAt: row.joined_at
  }
}

export function parseStringArray(raw: string): string[] {
  const parsed: unknown = JSON.parse(raw)
  return Array.isArray(parsed) ? parsed.filter((v): v is string => typeof v === 'string') : []
}

export function mapEventRow(row: TopicEventRow): TopicEventRecord {
  return {
    id: row.id,
    topicId: row.topic_id,
    seq: row.seq,
    authorKind: row.author_kind,
    authorId: row.author_id,
    kind: row.kind,
    digest: row.digest,
    body: row.body,
    mentions: parseStringArray(row.mentions_json),
    artifacts: parseStringArray(row.artifacts_json),
    ...(row.resolves_seq !== null ? { resolvesSeq: row.resolves_seq } : {}),
    ...(row.client_message_id !== null ? { clientMessageId: row.client_message_id } : {}),
    createdAt: row.created_at
  }
}
