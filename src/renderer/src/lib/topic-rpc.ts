import type {
  TopicArchiveInput,
  TopicCreateInput,
  TopicEventRecord,
  TopicGetInput,
  TopicListInput,
  TopicMemberAddInput,
  TopicMemberRecord,
  TopicPostInput,
  TopicReadInput,
  TopicRecord,
  TopicSummary
} from '../../../shared/topics/topic-schema'
import { callBotRpc, ownBotHost, type BotOnHost } from './bot-hosts'

export type TopicWakePayload = {
  member: TopicMemberRecord
  triggerEvent: TopicEventRecord
  unreadCount: number
}

export type TopicPostResult = {
  event: TopicEventRecord
  deliveryPlan: TopicWakePayload[]
}

export type TopicArchiveResult = {
  topic: TopicRecord
  event: TopicEventRecord
}

export type TopicGetResult = {
  topic: TopicRecord
  members: TopicMemberRecord[]
}

export function createTopic(params: TopicCreateInput, host?: BotOnHost): Promise<TopicRecord> {
  return callBotRpc<TopicRecord>(host ?? ownBotHost(), 'topic.create', params)
}

export function getTopic(params: TopicGetInput, host?: BotOnHost): Promise<TopicGetResult | null> {
  return callBotRpc<TopicGetResult | null>(host ?? ownBotHost(), 'topic.get', params)
}

export function addTopicMember(
  params: TopicMemberAddInput,
  host?: BotOnHost
): Promise<TopicMemberRecord> {
  return callBotRpc<TopicMemberRecord>(host ?? ownBotHost(), 'topic.members.add', params)
}

export function postTopicEvent(params: TopicPostInput, host?: BotOnHost): Promise<TopicPostResult> {
  return callBotRpc<TopicPostResult>(host ?? ownBotHost(), 'topic.post', params)
}

export function readTopicEvents(
  params: TopicReadInput,
  host?: BotOnHost
): Promise<TopicEventRecord[]> {
  return callBotRpc<TopicEventRecord[]>(host ?? ownBotHost(), 'topic.read', params)
}

export function listTopics(params: TopicListInput = {}, host?: BotOnHost): Promise<TopicSummary[]> {
  return callBotRpc<TopicSummary[]>(host ?? ownBotHost(), 'topic.list', params)
}

export function archiveTopic(
  params: TopicArchiveInput,
  host?: BotOnHost
): Promise<TopicArchiveResult> {
  return callBotRpc<TopicArchiveResult>(host ?? ownBotHost(), 'topic.archive', params)
}
