import { z } from 'zod'
import { lazyZodSchema } from '../schema/lazy-zod-schema'

export type TopicStatus = 'active' | 'archived'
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
/** Topic methods that write as their caller, so the dispatcher verifies the calling session for them. */
export const TOPIC_WRITE_METHOD_NAMES = ['topic.post', 'topic.archive'] as const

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
  lastReadSeq: number
  lastNotifiedSeq: number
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
  clientMessageId?: string
}

export type TopicReadInput = {
  topicId: string
  participantId: string
  /** Absent: from the participant's read position. */
  sinceSeq?: number
  /** Absent: TOPIC_READ_DEFAULT_LIMIT; at most TOPIC_READ_MAX_LIMIT. */
  limit?: number
}

export type TopicListInput = {
  participantId?: string
  ownerBotId?: string
  status?: TopicStatus
}

export type TopicArchiveInput = {
  topicId: string
  summary: string
}

/** Why a mentioned member was not woken. */
export type TopicWakeSkip = 'not-wakeable' | 'paused' | 'remote-host' | 'unreachable'

export type TopicWakeOutcome =
  | { participantId: string; woken: true }
  | { participantId: string; woken: false; reason: TopicWakeSkip }

export type TopicPostResult = {
  event: TopicEventRecord
  wakes: TopicWakeOutcome[]
  /** The budget ran out with this post. */
  paused: boolean
}

export type TopicArchiveResult = {
  topic: TopicRecord
  event: TopicEventRecord
}

export type TopicGetResult = {
  topic: TopicRecord
  members: TopicMemberRecord[]
}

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
    wakeable: z.boolean().optional()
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
    clientMessageId: z.string().min(1).optional()
  })
)

export const TopicReadParams: z.ZodType<TopicReadInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1),
    participantId: z.string().min(1),
    sinceSeq: z.number().int().nonnegative().optional(),
    limit: z.number().int().positive().max(TOPIC_READ_MAX_LIMIT).optional()
  })
)

export const TopicListParams: z.ZodType<TopicListInput> = lazyZodSchema(() =>
  z.object({
    participantId: z.string().min(1).optional(),
    ownerBotId: z.string().min(1).optional(),
    status: TopicStatusSchema.optional()
  })
)

export const TopicArchiveParams: z.ZodType<TopicArchiveInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1),
    summary: z.string().min(1)
  })
)

export const TopicGetParams: z.ZodType<TopicGetInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1)
  })
)
