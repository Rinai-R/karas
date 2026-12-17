import type { TopicEventRecord, TopicMemberRecord } from '../../shared/topics/topic-schema'
import type { TopicStore } from './topic-store'

export type TopicWakePayload = {
  member: TopicMemberRecord
  triggerEvent: TopicEventRecord
  unreadCount: number
}

export function planTopicDelivery(store: TopicStore, event: TopicEventRecord): TopicWakePayload[] {
  if (event.mentions.length === 0) {
    return []
  }

  const mentionedIds = new Set(event.mentions)
  const members = store.listMembers(event.topicId)
  const wakes: TopicWakePayload[] = []

  for (const member of members) {
    if (!member.wakeable) {
      continue
    }
    if (!mentionedIds.has(member.participantId)) {
      continue
    }
    if (member.participantId === event.authorId) {
      continue
    }

    wakes.push({
      member,
      triggerEvent: event,
      unreadCount: store.getUnreadCount(event.topicId, member.participantId)
    })
  }

  return wakes
}

export function formatUnreadDigestHint(
  unreadCount: number,
  latestDigests: readonly string[]
): string | null {
  if (unreadCount <= 0) {
    return null
  }

  const noun = unreadCount === 1 ? 'event' : 'events'
  const digests = latestDigests
    .map((d) => d.trim())
    .filter((d) => d.length > 0)
    .slice(0, 3)

  if (digests.length === 0) {
    return `Topic has ${unreadCount} unread ${noun}.`
  }

  return `Topic has ${unreadCount} unread ${noun}: ${digests.join(' | ')}`
}
