import {
  TopicArchiveParams,
  TopicCreateParams,
  TopicListParams,
  TopicMemberAddParams,
  TopicPostParams,
  TopicReadParams,
  type TopicArchiveInput,
  type TopicCreateInput,
  type TopicEventRecord,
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

export type TopicPostResult = {
  event: TopicEventRecord
  deliveryPlan: TopicWakePayload[]
}

export type TopicRpcHandlers = {
  'topic.create': (params: TopicCreateInput) => TopicRecord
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
