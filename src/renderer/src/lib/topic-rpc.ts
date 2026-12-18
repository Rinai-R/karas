import type {
  TopicArchiveInput,
  TopicArchiveResult,
  TopicCreateInput,
  TopicDigest,
  TopicDigestInput,
  TopicEventRecord,
  TopicGetInput,
  TopicGetResult,
  TopicListInput,
  TopicMemberAddInput,
  TopicMemberRecord,
  TopicPostInput,
  TopicPostResult,
  TopicReadResult,
  TopicReadInput,
  TopicRecord,
  TopicSummary
} from '../../../shared/topics/topic-schema'
import { callBotRpc, ownBotHost, type BotOnHost } from './bot-hosts'

export function createTopic(params: TopicCreateInput, host?: BotOnHost): Promise<TopicRecord> {
  return callBotRpc<TopicRecord>(host ?? ownBotHost(), 'topic.create', params)
}

export function getTopic(params: TopicGetInput, host?: BotOnHost): Promise<TopicGetResult | null> {
  return callBotRpc<TopicGetResult | null>(host ?? ownBotHost(), 'topic.get', params)
}

export function getTopicDigest(params: TopicDigestInput, host?: BotOnHost): Promise<TopicDigest> {
  return callBotRpc<TopicDigest>(host ?? ownBotHost(), 'topic.digest', params)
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

export async function readTopicEvents(
  params: TopicReadInput,
  host?: BotOnHost
): Promise<TopicEventRecord[]> {
  const { events } = await callBotRpc<TopicReadResult>(host ?? ownBotHost(), 'topic.read', params)
  return events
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
