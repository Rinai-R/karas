import * as z from 'zod'
import {
  TOPIC_READ_DEFAULT_LIMIT,
  TopicEventKindSchema,
  TopicParticipantKindSchema,
  TopicStatusSchema,
  type TopicEventRecord,
  type TopicGetResult,
  type TopicMemberRecord,
  type TopicOpenQuestion,
  type TopicSummary
} from '../../../../src/shared/topics/topic-schema'
import { isMobileMethodUnavailableError } from '../../transport/rpc/mobile-method-unavailable'
import type { RpcClient } from '../../transport/rpc/rpc-client-contract'
import { defineRpcOperation, runRpcOperation } from '../../transport/rpc/rpc-operation'
import { rpcResultVariant } from '../../transport/rpc/rpc-operation-result-reader'
import { RpcRefusedError } from '../../transport/rpc/rpc-refused-error'

export type TopicClient = Pick<RpcClient, 'sendRequest'>
const id = z.string().min(1)
const seq = z.number().int().positive()
const cursor = z.number().int().nonnegative()
const topic = z.object({
  id,
  ownerBotId: id,
  title: z.string(),
  itemUid: id.optional(),
  status: TopicStatusSchema,
  wakesSpent: cursor,
  wakesPaused: z.boolean(),
  createdAt: z.string(),
  updatedAt: z.string()
})
const member: z.ZodType<TopicMemberRecord> = z.object({
  topicId: id,
  participantId: id,
  participantKind: TopicParticipantKindSchema,
  hostId: id,
  roleLabel: z.string().optional(),
  wakeable: z.boolean(),
  lastReadSeq: cursor,
  lastNotifiedSeq: cursor,
  announcedSeq: cursor,
  joinedAt: z.string(),
  notificationMode: z.enum(['mentions', 'muted']).optional(),
  pendingWake: z.object({ reason: z.enum(['offline', 'unreachable']), seq }).optional()
})
const event: z.ZodType<TopicEventRecord> = z.object({
  id,
  topicId: id,
  seq,
  authorKind: TopicParticipantKindSchema,
  authorId: id,
  kind: TopicEventKindSchema,
  digest: z.string(),
  body: z.string(),
  mentions: z.array(id),
  artifacts: z.array(z.string()),
  resolvesSeq: seq.optional(),
  clientMessageId: id.optional(),
  createdAt: z.string()
})
const wake = z.object({ participantId: id, woken: z.boolean(), reason: z.string().optional() })

const list = defineRpcOperation({
  name: 'topic.list',
  method: 'topic.list',
  acceptance: 'require-result-or-throw-message',
  barrier: 'on-settle',
  read: rpcResultVariant(
    'topics',
    z.array(topic.extend({ latestSeq: cursor, unreadCount: cursor }))
  )
})
const get = defineRpcOperation({
  name: 'topic.get',
  method: 'topic.get',
  acceptance: 'require-result-or-throw-message',
  barrier: 'on-settle',
  read: rpcResultVariant(
    'topic',
    z
      .object({
        topic,
        members: z.array(member),
        item: z
          .object({ uid: id, number: z.number(), title: z.string(), status: z.string() })
          .optional()
      })
      .nullable()
  )
})
const digest = defineRpcOperation({
  name: 'topic.digest',
  method: 'topic.digest',
  acceptance: 'require-result-or-throw-message',
  barrier: 'on-settle',
  read: rpcResultVariant(
    'topic-digest',
    z.object({
      topicId: id,
      openQuestions: z.array(
        z.object({ seq, authorId: id, digest: z.string(), asksYou: z.boolean() })
      ),
      members: z.array(z.object({ participantId: id, lastPostSeq: cursor })),
      waitingOnYou: z.array(z.object({ participantId: id, title: z.string() }))
    })
  )
})
const read = defineRpcOperation({
  name: 'topic.read',
  method: 'topic.read',
  acceptance: 'require-result-or-throw-message',
  barrier: 'on-settle',
  read: rpcResultVariant('topic-events', z.object({ events: z.array(event) }))
})
export const topicPost = defineRpcOperation({
  name: 'topic.post',
  method: 'topic.post',
  acceptance: 'require-result-or-throw-message',
  barrier: 'on-settle',
  read: rpcResultVariant(
    'topic-post',
    z.object({
      event,
      wakes: z.array(wake),
      paused: z.boolean(),
      itemSyncError: z.string().optional()
    })
  )
})
export const topicNotifications = defineRpcOperation({
  name: 'topic.members.notifications',
  method: 'topic.members.notifications',
  acceptance: 'require-result-or-throw-message',
  barrier: 'on-settle',
  read: rpcResultVariant('topic-member', member)
})
export const topicRetry = defineRpcOperation({
  name: 'topic.wakes.retry',
  method: 'topic.wakes.retry',
  acceptance: 'require-result-or-throw-message',
  barrier: 'on-settle',
  read: rpcResultVariant('topic-wake', wake)
})

/** Only the list probes availability. A refusal on a post must never send it to a group. */
export async function listPhoneTopics(
  client: TopicClient,
  ownerBotId: string,
  signal?: AbortSignal
) {
  try {
    const topics = await runRpcOperation(client, list, { ownerBotId }, { signal })
    return topics.filter((entry) => entry.ownerBotId === ownerBotId)
  } catch (error) {
    if (
      error instanceof RpcRefusedError &&
      isMobileMethodUnavailableError(error.code, error.message)
    ) {
      return null
    }
    throw error
  }
}

export async function readTopicPage(
  client: TopicClient,
  topicId: string,
  sinceSeq: number,
  limit: number,
  signal?: AbortSignal
) {
  const { events } = await runRpcOperation(client, read, { topicId, sinceSeq, limit }, { signal })
  if (
    events.length > limit ||
    events.some((entry, index) => entry.topicId !== topicId || entry.seq !== sinceSeq + index + 1)
  ) {
    throw new Error('Unexpected topic page')
  }
  return events
}

export type PhoneTopic = TopicGetResult & {
  events: TopicEventRecord[]
  openQuestions: TopicOpenQuestion[]
  lastPosts: Map<string, number>
  waiting: Map<string, string>
}

/** Open at the newest page and catch up from the last contiguous read, even after sending. */
export async function readPhoneTopic(
  client: TopicClient,
  summary: TopicSummary,
  previous: PhoneTopic | undefined,
  signal: AbortSignal,
  refresh: boolean
): Promise<PhoneTopic> {
  const topicId = summary.id
  const limit = TOPIC_READ_DEFAULT_LIMIT
  let since = previous?.events.at(-1)?.seq ?? Math.max(0, summary.latestSeq - limit)
  const next: TopicEventRecord[] = []
  for (;;) {
    const page = await readTopicPage(client, topicId, since, limit, signal)
    next.push(...page)
    since += page.length
    if (signal.aborted) {
      throw signal.reason
    }
    if (page.length < limit) {
      break
    }
  }
  if (previous && !next.length && !refresh) {
    return previous
  }
  const [detail, overview] = await Promise.all([
    runRpcOperation(client, get, { topicId }, { signal }),
    runRpcOperation(client, digest, { topicId }, { signal })
  ])
  if (
    detail?.topic.id !== topicId ||
    detail.topic.ownerBotId !== summary.ownerBotId ||
    overview.topicId !== topicId ||
    detail.members.some((entry) => entry.topicId !== topicId)
  ) {
    throw new Error('Unexpected topic details')
  }
  return {
    ...detail,
    events: previous ? (next.length ? previous.events.concat(next) : previous.events) : next,
    openQuestions: overview.openQuestions,
    lastPosts: new Map(overview.members.map((entry) => [entry.participantId, entry.lastPostSeq])),
    waiting: new Map(overview.waitingOnYou.map((entry) => [entry.participantId, entry.title]))
  }
}
