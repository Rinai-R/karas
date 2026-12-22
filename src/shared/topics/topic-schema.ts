import { z } from 'zod'
import { lazyZodSchema } from '../schema/lazy-zod-schema'

export type TopicStatus = 'active' | 'archived'
export type TopicNotificationMode = 'mentions' | 'muted'
export type TopicWakeFailure = 'offline' | 'unreachable'
export type TopicParticipantKind = 'human' | 'bot' | 'worker'
export type TopicEventKind = 'note' | 'artifact' | 'question' | 'decision' | 'summary'

export const TopicStatusSchema: z.ZodType<TopicStatus> = lazyZodSchema(() =>
  z.enum(['active', 'archived'])
)

export const TopicParticipantKindSchema: z.ZodType<TopicParticipantKind> = lazyZodSchema(() =>
  z.enum(['human', 'bot', 'worker'])
)

export const TopicEventKindSchema: z.ZodType<TopicEventKind> = lazyZodSchema(() =>
  z.enum(['note', 'artifact', 'question', 'decision', 'summary'])
)

/** The person who owns this Orca: a member of every Topic, never woken. */
export const TOPIC_OWNER_PARTICIPANT_ID = 'human:owner'
/** Wakes a Topic may make before the person speaks again; then it pauses. */
export const TOPIC_WAKE_BUDGET = 60
/** Unread headlines a wake carries; the rest are read on demand. */
export const TOPIC_WAKE_UNREAD_LINES = 12
export const TOPIC_READ_DEFAULT_LIMIT = 50
export const TOPIC_READ_MAX_LIMIT = 200
/** Topic methods that act as their caller (post, archive, or read as that member), so the dispatcher
 *  verifies the calling session for them. */
export const TOPIC_CALLER_METHOD_NAMES = [
  'topic.create',
  'topic.members.add',
  'topic.post',
  'topic.archive',
  'topic.read',
  'topic.list',
  'topic.status',
  'topic.digest',
  'topic.members.notifications',
  'topic.wakes.retry'
] as const

export type TopicRecord = {
  id: string
  ownerBotId: string
  title: string
  itemUid?: string
  status: TopicStatus
  /** Wakes made since the person last spoke. */
  wakesSpent: number
  /** The budget ran out; nobody is woken until the person posts. */
  wakesPaused: boolean
  createdAt: string
  updatedAt: string
}

export type TopicMemberRecord = {
  topicId: string
  participantKind: TopicParticipantKind
  hostId: string
  participantId: string
  roleLabel?: string
  wakeable: boolean
  notificationMode?: TopicNotificationMode
  pendingWake?: { seq: number; reason: TopicWakeFailure }
  lastReadSeq: number
  lastNotifiedSeq: number
  /** Posts up to here were named to the member in a Topic status note. */
  announcedSeq: number
  joinedAt: string
}

export type TopicEventRecord = {
  id: string
  topicId: string
  seq: number
  authorKind: TopicParticipantKind
  authorId: string
  kind: TopicEventKind
  digest: string
  body: string
  mentions: string[]
  artifacts: string[]
  /** A decision names the question it settles. */
  resolvesSeq?: number
  clientMessageId?: string
  createdAt: string
}

export type TopicSummary = TopicRecord & {
  latestSeq: number
  unreadCount: number
}

export type TopicCreateInput = {
  ownerBotId: string
  title: string
  itemUid?: string
}

export type TopicMemberAddInput = {
  topicId: string
  participantKind: TopicParticipantKind
  hostId: string
  participantId: string
  roleLabel?: string
  /** Absent: not woken by mentions. */
  wakeable?: boolean
  notificationMode?: TopicNotificationMode
}

/** Who wrote a post, derived from the calling session or person, never from the request. */
export type TopicAuthor = {
  kind: TopicParticipantKind
  id: string
}

export type TopicPostInput = {
  topicId: string
  kind: TopicEventKind
  digest: string
  body: string
  mentions?: string[]
  artifacts?: string[]
  /** Only on a decision: the open question it settles. */
  resolvesSeq?: number
  clientMessageId?: string
}

/** Read as the calling member; the host names who that is. */
export type TopicReadInput = {
  topicId: string
  /** Absent: from the participant's read position. */
  sinceSeq?: number
  /** Absent: TOPIC_READ_DEFAULT_LIMIT; at most TOPIC_READ_MAX_LIMIT. */
  limit?: number
}

/** The calling member's Topics. */
export type TopicListInput = {
  ownerBotId?: string
  status?: TopicStatus
}

/** A question nobody has decided yet. */
export type TopicOpenQuestion = {
  seq: number
  authorId: string
  digest: string
  /** The caller is among those it mentions. */
  asksYou: boolean
}

/** What a member has not seen of one Topic, worked out from the records alone. */
export type TopicStatusEntry = {
  topicId: string
  title: string
  status: TopicStatus
  latestSeq: number
  /** Posts by others past the member's read position. */
  unreadCount: number
  /** Unread posts that mention the member. */
  unreadMentions: number
  /** Unread decisions, newest last. */
  newDecisions: { seq: number; digest: string }[]
  openQuestions: TopicOpenQuestion[]
}

export type TopicStatusResult = {
  participantId: string
  topics: TopicStatusEntry[]
}

/** Members waiting on the person, as the agent status store reports them now. */
export type TopicMemberAsk = {
  participantId: string
  kind: 'permission' | 'question'
  title: string
}

/** One Topic at a glance, computed from its records and members' live status, never by a model. */
export type TopicDigest = {
  topicId: string
  openQuestions: TopicOpenQuestion[]
  decisions: { seq: number; digest: string; resolvesSeq?: number }[]
  artifacts: { seq: number; authorId: string; path: string }[]
  members: {
    participantId: string
    participantKind: TopicParticipantKind
    hostId: string
    lastPostSeq: number
    lastReadSeq: number
  }[]
  waitingOnYou: TopicMemberAsk[]
}

export type TopicDigestInput = { topicId: string }

export type TopicArchiveInput = {
  topicId: string
  summary?: string
}

/** Why a mentioned member was not woken. */
export type TopicWakeSkip = 'not-wakeable' | 'paused' | 'muted' | 'archived' | TopicWakeFailure

export type TopicWakeOutcome =
  | { participantId: string; woken: true }
  | { participantId: string; woken: false; reason: TopicWakeSkip; retryable?: true }

export type TopicPostResult = {
  event: TopicEventRecord
  wakes: TopicWakeOutcome[]
  itemSyncError?: string
  /** The budget ran out with this post. */
  paused: boolean
  /** For an agent: what changed in its Topics since it was last told. */
  note?: string
}

export type TopicReadResult = {
  events: TopicEventRecord[]
  /** For an agent: what changed in its Topics since it was last told. */
  note?: string
}

export type TopicArchiveResult = {
  topic: TopicRecord
  event: TopicEventRecord
}

export type TopicLinkedItem = { uid: string; number: number; title: string; status: string }

export type TopicGetResult = {
  topic: TopicRecord
  members: TopicMemberRecord[]
  item?: TopicLinkedItem
}

export type TopicItemLinkInput =
  | { topicId: string; action: 'link'; itemUid: string }
  | { topicId: string; action: 'create' | 'unlink' }

export type TopicMemberTarget = { topicId: string; participantId: string }
export type TopicNotificationInput = TopicMemberTarget & { notificationMode: TopicNotificationMode }

export const TopicItemLinkParams: z.ZodType<TopicItemLinkInput> = lazyZodSchema(() =>
  z.discriminatedUnion('action', [
    z.object({ topicId: z.string().min(1), action: z.literal('link'), itemUid: z.string().min(1) }),
    z.object({ topicId: z.string().min(1), action: z.enum(['create', 'unlink']) })
  ])
)

export const TopicWakeRetryParams = lazyZodSchema(() =>
  z.object({ topicId: z.string().min(1), participantId: z.string().min(1) })
)

const notificationMode = lazyZodSchema(() => z.enum(['mentions', 'muted']))

export const TopicNotificationParams: z.ZodType<TopicNotificationInput> = lazyZodSchema(() =>
  TopicWakeRetryParams.extend({ notificationMode })
)

export type TopicGetInput = {
  topicId: string
}

export const TopicCreateParams: z.ZodType<TopicCreateInput> = lazyZodSchema(() =>
  z.object({
    ownerBotId: z.string().min(1),
    title: z.string().min(1),
    itemUid: z.string().min(1).optional()
  })
)

export const TopicMemberAddParams: z.ZodType<TopicMemberAddInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1),
    participantKind: TopicParticipantKindSchema,
    hostId: z.string().min(1),
    participantId: z.string().min(1),
    roleLabel: z.string().min(1).optional(),
    wakeable: z.boolean().optional(),
    notificationMode: notificationMode.optional()
  })
)

export const TopicPostParams: z.ZodType<TopicPostInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1),
    kind: TopicEventKindSchema,
    digest: z.string().min(1),
    body: z.string(),
    mentions: z.array(z.string().min(1)).optional(),
    artifacts: z.array(z.string().min(1)).optional(),
    resolvesSeq: z.number().int().positive().optional(),
    clientMessageId: z.string().min(1).optional()
  })
)

export const TopicReadParams: z.ZodType<TopicReadInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1),
    sinceSeq: z.number().int().nonnegative().optional(),
    limit: z.number().int().positive().max(TOPIC_READ_MAX_LIMIT).optional()
  })
)

export const TopicListParams: z.ZodType<TopicListInput> = lazyZodSchema(() =>
  z.object({
    ownerBotId: z.string().min(1).optional(),
    status: TopicStatusSchema.optional()
  })
)

export const TopicArchiveParams: z.ZodType<TopicArchiveInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1),
    summary: z.string().min(1).optional()
  })
)

export const TopicGetParams: z.ZodType<TopicGetInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1)
  })
)

export const TopicStatusParams: z.ZodType<Record<string, never>> = lazyZodSchema(() =>
  z.object({}).strict()
)

export const TopicDigestParams: z.ZodType<TopicDigestInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1)
  })
)
