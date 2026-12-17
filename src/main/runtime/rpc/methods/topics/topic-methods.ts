import {
  TopicArchiveParams,
  TopicCreateParams,
  TopicGetParams,
  TopicListParams,
  TopicMemberAddParams,
  TopicPostParams,
  TopicReadParams,
  type TopicArchiveInput,
  type TopicCreateInput,
  type TopicEventRecord,
  type TopicGetInput,
  type TopicListInput,
  type TopicMemberAddInput,
  type TopicMemberRecord,
  type TopicPostInput,
  type TopicReadInput,
  type TopicRecord,
  type TopicSummary
} from '../../../../../shared/topics/topic-schema'
import { planTopicDelivery, type TopicWakePayload } from '../../../../topics/topic-delivery'
import { TopicStore, type TopicArchiveResult } from '../../../../topics/topic-store'
import type { OrchestrationDb } from '../../../orchestration/db/orchestration-db'
import { defineMethod, notShared } from '../../core'

export type TopicPostResult = {
  event: TopicEventRecord
  deliveryPlan: TopicWakePayload[]
}

export type TopicGetResult = {
  topic: TopicRecord
  members: TopicMemberRecord[]
}

export type TopicRpcHandlers = {
  'topic.create': (params: TopicCreateInput) => TopicRecord
  'topic.get': (params: TopicGetInput) => TopicGetResult | null
  'topic.members.add': (params: TopicMemberAddInput) => TopicMemberRecord
  'topic.post': (params: TopicPostInput) => TopicPostResult
  'topic.read': (params: TopicReadInput) => TopicEventRecord[]
  'topic.list': (params?: TopicListInput) => TopicSummary[]
  'topic.archive': (params: TopicArchiveInput) => TopicArchiveResult
}

export function createTopicRpcHandlers(getDb: () => OrchestrationDb): TopicRpcHandlers {
  const getStore = (): TopicStore => new TopicStore(getDb().db)

  return {
    'topic.create'(params: TopicCreateInput): TopicRecord {
      const input = TopicCreateParams.parse(params)
      return getStore().createTopic(input)
    },

    'topic.get'(params: TopicGetInput): TopicGetResult | null {
      const input = TopicGetParams.parse(params)
      const store = getStore()
      const topic = store.getTopic(input.topicId)
      if (!topic) {
        return null
      }
      return { topic, members: store.listMembers(input.topicId) }
    },

    'topic.members.add'(params: TopicMemberAddInput): TopicMemberRecord {
      const input = TopicMemberAddParams.parse(params)
      return getStore().addMember(input)
    },

    'topic.post'(params: TopicPostInput): TopicPostResult {
      const input = TopicPostParams.parse(params)
      const store = getStore()
      const event = store.postEvent(input)
      const deliveryPlan = planTopicDelivery(store, event)
      return { event, deliveryPlan }
    },

    'topic.read'(params: TopicReadInput): TopicEventRecord[] {
      const input = TopicReadParams.parse(params)
      return getStore().readEvents(input)
    },

    'topic.list'(params: TopicListInput = {}): TopicSummary[] {
      const input = TopicListParams.parse(params)
      return getStore().listTopics(input)
    },

    'topic.archive'(params: TopicArchiveInput): TopicArchiveResult {
      const input = TopicArchiveParams.parse(params)
      return getStore().archiveTopic(input)
    }
  }
}

export const TOPIC_RPC_METHODS = [
  defineMethod({
    name: 'topic.create',
    ...notShared('workspace'),
    params: TopicCreateParams,
    handler: (params, { runtime }): TopicRecord =>
      new TopicStore(runtime.getOrchestrationDb().db).createTopic(params)
  }),
  defineMethod({
    name: 'topic.get',
    ...notShared('workspace'),
    params: TopicGetParams,
    handler: (params, { runtime }): TopicGetResult | null => {
      const store = new TopicStore(runtime.getOrchestrationDb().db)
      const topic = store.getTopic(params.topicId)
      if (!topic) {
        return null
      }
      return { topic, members: store.listMembers(params.topicId) }
    }
  }),
  defineMethod({
    name: 'topic.members.add',
    ...notShared('workspace'),
    params: TopicMemberAddParams,
    handler: (params, { runtime }): TopicMemberRecord =>
      new TopicStore(runtime.getOrchestrationDb().db).addMember(params)
  }),
  defineMethod({
    name: 'topic.post',
    ...notShared('workspace'),
    params: TopicPostParams,
    handler: (params, { runtime }): TopicPostResult => {
      const store = new TopicStore(runtime.getOrchestrationDb().db)
      const event = store.postEvent(params)
      const deliveryPlan = planTopicDelivery(store, event)
      return { event, deliveryPlan }
    }
  }),
  defineMethod({
    name: 'topic.read',
    ...notShared('workspace'),
    params: TopicReadParams,
    handler: (params, { runtime }): TopicEventRecord[] =>
      new TopicStore(runtime.getOrchestrationDb().db).readEvents(params)
  }),
  defineMethod({
    name: 'topic.list',
    ...notShared('workspace'),
    params: TopicListParams,
    handler: (params, { runtime }): TopicSummary[] =>
      new TopicStore(runtime.getOrchestrationDb().db).listTopics(params)
  }),
  defineMethod({
    name: 'topic.archive',
    ...notShared('workspace'),
    params: TopicArchiveParams,
    handler: (params, { runtime }): TopicArchiveResult =>
      new TopicStore(runtime.getOrchestrationDb().db).archiveTopic(params)
  })
] as const
