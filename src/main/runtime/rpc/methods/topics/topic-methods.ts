import {
  TOPIC_OWNER_PARTICIPANT_ID,
  TopicArchiveParams,
  TopicCreateParams,
  TopicDigestParams,
  TopicGetParams,
  TopicListParams,
  TopicItemLinkParams,
  TopicNotificationParams,
  TopicWakeRetryParams,
  TopicMemberAddParams,
  TopicPostParams,
  TopicReadParams,
  TopicStatusParams,
  type TopicArchiveResult,
  type TopicAuthor,
  type TopicDigest,
  type TopicGetResult,
  type TopicMemberRecord,
  type TopicPostResult,
  type TopicReadResult,
  type TopicRecord,
  type TopicStatusResult,
  type TopicSummary
} from '../../../../../shared/topics/topic-schema'
import { botOfSession } from '../../../../bots/bot-session-tabs'
import { TopicStore } from '../../../../topics/topic-store'
import {
  retryTopicWake,
  wakeTopicMembers,
  type TopicWakeDelivery
} from '../../../../topics/topic-wake'
import { sessionCallerOf } from '../../../orchestration/addressing/orchestration-caller-identity'
import { OrchestrationError } from '../../../orchestration/orchestration-error'
import { isPersonRpcCaller } from '../../callers/rpc-caller-identity'
import { defineMethod, notShared, type RpcContext } from '../../core'
import { deliverTopicWake } from './topic-wake-delivery'
import { topicMemberAsks } from './topic-member-asks'
import { getTopicItem, linkTopicItem, requireTopicItem, syncTopicItem } from './topic-items'

export type TopicAuthorContext = Pick<
  RpcContext,
  'orchestrationCaller' | 'orchestrationCompatibilityEvidence' | 'caller' | 'plugin'
> & {
  runtime: Pick<RpcContext['runtime'], 'verifyOrchestrationCompatibilityCaller'> & {
    bots: Parameters<typeof botOfSession>[0]
  }
}

/** Who is writing: a bot from its own chat, a worker as its session or the terminal it runs in (as
 *  that terminal's launch token proves), or the person from a window or phone. Nothing in the
 *  request can claim another author. */
export function topicAuthorOf(ctx: TopicAuthorContext): TopicAuthor {
  const session = sessionCallerOf(ctx.orchestrationCaller)
  if (session) {
    const bot = botOfSession(ctx.runtime.bots, session.sessionId)
    return bot ? { kind: 'bot', id: bot.id } : { kind: 'worker', id: session.address }
  }
  const terminal = ctx.runtime.verifyOrchestrationCompatibilityCaller(
    ctx.orchestrationCompatibilityEvidence
  )
  if (terminal) {
    return { kind: 'worker', id: terminal.terminalHandle }
  }
  if (isPersonRpcCaller(ctx)) {
    return { kind: 'human', id: TOPIC_OWNER_PARTICIPANT_ID }
  }
  throw new OrchestrationError(
    'forbidden',
    'Post to a Topic from an agent session or from the Karas window; this caller has no identity a Topic can name.',
    { effectsApplied: false }
  )
}

function store(ctx: RpcContext): TopicStore {
  return new TopicStore(ctx.runtime.getOrchestrationDb().db)
}

/** What changed in the caller's other Topics, said once like every status note; agents only. */
function statusNote(ctx: RpcContext, author: TopicAuthor): { note?: string } {
  if (author.kind === 'human') {
    return {}
  }
  const note = ctx.runtime.topicStatusbar.note(author.id)
  note?.commit()
  return note ? { note: note.text } : {}
}

function requirePerson(ctx: RpcContext): void {
  if (!isPersonRpcCaller(ctx)) {
    throw new OrchestrationError('forbidden', 'Only the owner can link Topic items.', {
      effectsApplied: false
    })
  }
}

function requireNotificationAccess(
  ctx: RpcContext,
  topics: TopicStore,
  topicId: string,
  participantId: string
): void {
  if (isPersonRpcCaller(ctx)) {
    return
  }
  const author = topicAuthorOf(ctx)
  if (author.id !== participantId && author.id !== topics.getTopic(topicId)?.ownerBotId) {
    throw new OrchestrationError(
      'forbidden',
      'Only the member or Topic owner can manage these notifications.',
      { effectsApplied: false }
    )
  }
}

function delivery(ctx: RpcContext): TopicWakeDelivery {
  return (member, mail, event) => deliverTopicWake(ctx.runtime, event, member, mail)
}

export const TOPIC_RPC_METHODS = [
  defineMethod({
    name: 'topic.create',
    ...notShared('workspace'),
    params: TopicCreateParams,
    handler: async (params, ctx): Promise<TopicRecord> => {
      if (!params.itemUid) {
        return store(ctx).createTopic(params)
      }
      if (!isPersonRpcCaller(ctx)) {
        const author = topicAuthorOf(ctx)
        if (author.kind !== 'bot' || author.id !== params.ownerBotId) {
          throw new OrchestrationError(
            'forbidden',
            'Only the owning bot or person can link this Item.',
            { effectsApplied: false }
          )
        }
      }
      const item = await requireTopicItem(ctx.runtime, params.ownerBotId, params.itemUid)
      return store(ctx).createTopic({ ...params, itemUid: item.uid })
    }
  }),
  defineMethod({
    name: 'topic.get',
    ...notShared('workspace'),
    params: TopicGetParams,
    handler: async (params, ctx): Promise<TopicGetResult | null> => {
      const topics = store(ctx)
      const topic = topics.getTopic(params.topicId)
      if (!topic) {
        return null
      }
      const item =
        topic.itemUid && isPersonRpcCaller(ctx) ? await getTopicItem(ctx.runtime, topic) : undefined
      return { topic, members: topics.listMembers(topic.id), ...(item ? { item } : {}) }
    }
  }),
  defineMethod({
    name: 'topic.item.link',
    ...notShared('workspace'),
    params: TopicItemLinkParams,
    handler: (params, ctx) => {
      requirePerson(ctx)
      return linkTopicItem(ctx.runtime, store(ctx), params)
    }
  }),
  defineMethod({
    name: 'topic.members.add',
    ...notShared('workspace'),
    params: TopicMemberAddParams,
    handler: (params, ctx): TopicMemberRecord => {
      const topics = store(ctx)
      if (params.notificationMode || topics.getMember(params.topicId, params.participantId)) {
        requireNotificationAccess(ctx, topics, params.topicId, params.participantId)
      }
      return topics.addMember(params)
    }
  }),
  defineMethod({
    name: 'topic.members.notifications',
    ...notShared('workspace'),
    params: TopicNotificationParams,
    handler: (params, ctx) => {
      const topics = store(ctx)
      requireNotificationAccess(ctx, topics, params.topicId, params.participantId)
      return topics.setNotificationMode(params)
    }
  }),
  defineMethod({
    name: 'topic.wakes.retry',
    ...notShared('workspace'),
    params: TopicWakeRetryParams,
    handler: (params, ctx) => {
      const topics = store(ctx)
      requireNotificationAccess(ctx, topics, params.topicId, params.participantId)
      return retryTopicWake(topics, params, delivery(ctx))
    }
  }),
  defineMethod({
    name: 'topic.post',
    ...notShared('workspace'),
    params: TopicPostParams,
    handler: async (params, ctx): Promise<TopicPostResult> => {
      const topics = store(ctx)
      const author = topicAuthorOf(ctx)
      const { event, inserted } = topics.postEvent(params, author)
      const [result, progress] = await Promise.all([
        inserted
          ? wakeTopicMembers(topics, event, delivery(ctx))
          : { wakes: [], paused: topics.getTopic(event.topicId)?.wakesPaused === true },
        syncTopicItem(ctx.runtime, topics, event).then(
          () => ({}),
          () => ({
            itemSyncError:
              'Post saved. Item progress is pending. Retry the post with the same message ID or publish the next decision or artifact.'
          })
        )
      ])
      return { event, ...result, ...progress, ...(inserted ? statusNote(ctx, author) : {}) }
    }
  }),
  defineMethod({
    name: 'topic.read',
    ...notShared('workspace'),
    params: TopicReadParams,
    handler: (params, ctx): TopicReadResult => {
      const author = topicAuthorOf(ctx)
      const events = store(ctx).readEvents(author.id, params)
      return { events, ...statusNote(ctx, author) }
    }
  }),
  defineMethod({
    name: 'topic.list',
    ...notShared('workspace'),
    params: TopicListParams,
    handler: (params, ctx): TopicSummary[] =>
      store(ctx).views.listTopics(topicAuthorOf(ctx).id, params)
  }),
  defineMethod({
    name: 'topic.status',
    ...notShared('workspace'),
    params: TopicStatusParams,
    handler: (_params, ctx): TopicStatusResult => {
      const { id } = topicAuthorOf(ctx)
      return { participantId: id, topics: store(ctx).views.statusOf(id) }
    }
  }),
  defineMethod({
    name: 'topic.digest',
    ...notShared('workspace'),
    params: TopicDigestParams,
    handler: async (params, ctx): Promise<TopicDigest> => {
      const topics = store(ctx)
      const digest = topics.views.digestOf(params.topicId, topicAuthorOf(ctx).id)
      const waitingOnYou = await topicMemberAsks(ctx.runtime, topics.listMembers(params.topicId))
      return { ...digest, waitingOnYou }
    }
  }),
  defineMethod({
    name: 'topic.archive',
    ...notShared('workspace'),
    params: TopicArchiveParams,
    handler: (params, ctx): TopicArchiveResult =>
      store(ctx).archiveTopic(params, topicAuthorOf(ctx))
  })
] as const
