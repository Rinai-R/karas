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

export type TopicRecord = {
  id: string
  ownerBotId: string
  title: string
  itemUid?: string
  status: TopicStatus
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

export type TopicSummary = {
  id: string
  ownerBotId: string
  title: string
  itemUid?: string
  status: TopicStatus
  latestSeq: number
  unreadCount: number
  createdAt: string
  updatedAt: string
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
  wakeable: boolean
}

export type TopicPostInput = {
  topicId: string
  authorKind: TopicParticipantKind
  authorId: string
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
  sinceSeq?: number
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
  authorId: string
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
    wakeable: z.boolean()
  })
)

export const TopicPostParams: z.ZodType<TopicPostInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1),
    authorKind: TopicParticipantKindSchema,
    authorId: z.string().min(1),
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
    limit: z.number().int().positive().optional()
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
    summary: z.string().min(1),
    authorId: z.string().min(1)
  })
)

export const TopicGetParams: z.ZodType<TopicGetInput> = lazyZodSchema(() =>
  z.object({
    topicId: z.string().min(1)
  })
)
