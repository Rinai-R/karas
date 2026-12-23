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
import { findBotTerminalOwner } from '../../../../bots/bot-home-terminal'
import type { TopicRemote } from '../../../../topics/topic-ops'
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
import {
  archiveWithProgress,
  getTopicItem,
  linkTopicItem,
  requireTopicItem,
  syncTopicItem
} from './topic-items'

export type TopicAuthorContext = Pick<
  RpcContext,
  'runtime' | 'orchestrationCaller' | 'orchestrationCompatibilityEvidence' | 'caller' | 'plugin'
>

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
    const owner = findBotTerminalOwner(ctx.runtime, terminal.terminalHandle)
    if (owner && owner.incarnation === terminal.processIncarnation) {
      return { kind: 'bot', id: owner.botId }
    }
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

function store(ctx: RpcContext): TopicRemote {
  return ctx.runtime.getTopicStore()
}

/** What changed in the caller's other Topics, said once like every status note; agents only. */
async function statusNote(ctx: RpcContext, author: TopicAuthor): Promise<{ note?: string }> {
  if (author.kind === 'human') {
    return {}
  }
  const note = await ctx.runtime.topicStatusbar.note(author.id)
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

async function requireNotificationAccess(
  ctx: RpcContext,
  topics: TopicRemote,
  topicId: string,
  participantId: string
): Promise<void> {
  if (isPersonRpcCaller(ctx)) {
    return
  }
  const author = topicAuthorOf(ctx)
  if (author.id !== participantId && author.id !== (await topics.getTopic(topicId))?.ownerBotId) {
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
      const topic = await topics.getTopic(params.topicId)
      if (!topic) {
        return null
      }
      const item =
        topic.itemUid && isPersonRpcCaller(ctx) ? await getTopicItem(ctx.runtime, topic) : undefined
      return { topic, members: await topics.listMembers(topic.id), ...(item ? { item } : {}) }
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
    handler: async (params, ctx): Promise<TopicMemberRecord> => {
      const topics = store(ctx)
      if (
        params.notificationMode ||
        (await topics.getMember(params.topicId, params.participantId))
      ) {
        await requireNotificationAccess(ctx, topics, params.topicId, params.participantId)
      }
      return topics.addMember(params)
    }
  }),
  defineMethod({
    name: 'topic.members.notifications',
    ...notShared('workspace'),
    params: TopicNotificationParams,
    handler: async (params, ctx) => {
      const topics = store(ctx)
      await requireNotificationAccess(ctx, topics, params.topicId, params.participantId)
      return topics.setNotificationMode(params)
    }
  }),
  defineMethod({
    name: 'topic.wakes.retry',
    ...notShared('workspace'),
    params: TopicWakeRetryParams,
    handler: async (params, ctx) => {
      const topics = store(ctx)
      await requireNotificationAccess(ctx, topics, params.topicId, params.participantId)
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
      const { event, inserted } = await topics.postEvent(params, author)
      const [result, progress] = await Promise.all([
        inserted
          ? wakeTopicMembers(topics, event, delivery(ctx))
          : topics
              .getTopic(event.topicId)
              .then((topic) => ({ wakes: [], paused: topic?.wakesPaused === true })),
        syncTopicItem(ctx.runtime, topics, event).then(
          () => ({}),
          () => ({
            itemSyncError:
              'Post saved. Item progress is pending. Retry the post with the same message ID or publish the next decision or artifact.'
          })
        )
      ])
      return { event, ...result, ...progress, ...(inserted ? await statusNote(ctx, author) : {}) }
    }
  }),
  defineMethod({
    name: 'topic.read',
    ...notShared('workspace'),
    params: TopicReadParams,
    handler: async (params, ctx): Promise<TopicReadResult> => {
      const author = topicAuthorOf(ctx)
      const events = await store(ctx).readEvents(author.id, params)
      return { events, ...(await statusNote(ctx, author)) }
    }
  }),
  defineMethod({
    name: 'topic.list',
    ...notShared('workspace'),
    params: TopicListParams,
    handler: (params, ctx): Promise<TopicSummary[]> =>
      store(ctx).views.listTopics(topicAuthorOf(ctx).id, params)
  }),
  defineMethod({
    name: 'topic.status',
    ...notShared('workspace'),
    params: TopicStatusParams,
    handler: async (_params, ctx): Promise<TopicStatusResult> => {
      const { id } = topicAuthorOf(ctx)
      return { participantId: id, topics: await store(ctx).views.statusOf(id) }
    }
  }),
  defineMethod({
    name: 'topic.digest',
    ...notShared('workspace'),
    params: TopicDigestParams,
    handler: async (params, ctx): Promise<TopicDigest> => {
      const topics = store(ctx)
      const digest = await topics.views.digestOf(params.topicId, topicAuthorOf(ctx).id)
      const waitingOnYou = await topicMemberAsks(
        ctx.runtime,
        await topics.listMembers(params.topicId)
      )
      return { ...digest, waitingOnYou }
    }
  }),
  defineMethod({
    name: 'topic.archive',
    ...notShared('workspace'),
    params: TopicArchiveParams,
    handler: (params, ctx): Promise<TopicArchiveResult> =>
      archiveWithProgress(ctx.runtime, store(ctx), params, topicAuthorOf(ctx))
  })
] as const
