import { callBotRpc, ownBotHost } from '@/lib/bot-hosts'
import { translate } from '@/i18n/i18n'
import {
  archiveTopic,
  getTopic,
  getTopicDigest,
  postTopicEvent,
  readTopicEvents
} from '@/lib/topic-rpc'
import {
  TOPIC_READ_MAX_LIMIT,
  type TopicDigest,
  type TopicEventRecord,
  type TopicGetResult,
  type TopicItemLinkInput,
  type TopicMemberRecord,
  type TopicMemberTarget,
  type TopicNotificationInput,
  type TopicWakeOutcome,
  type TopicWakeSkip
} from '../../../../shared/topics/topic-schema'
import type { TopicComposerSubmitPayload } from './TopicComposer'

export type TopicOverviewAction =
  | ({ kind: 'notifications' } & Omit<TopicNotificationInput, 'topicId'>)
  | ({ kind: 'retry' } & Omit<TopicMemberTarget, 'topicId'>)
  | { kind: 'item'; action: 'create' | 'unlink' }
  | { kind: 'item'; action: 'link'; itemUid: string }

export type TopicPaneAction =
  | TopicOverviewAction
  | { kind: 'post'; payload: TopicComposerSubmitPayload }
  | { kind: 'archive' }

export type TopicPaneData = TopicGetResult & {
  events: TopicEventRecord[]
  digest: TopicDigest | null
}

/** Read from the last displayed event so a concurrent reply before an owner's post isn't skipped. */
async function readEvents(
  topicId: string,
  previous: TopicEventRecord[]
): Promise<TopicEventRecord[]> {
  let events = previous
  for (;;) {
    const page = await readTopicEvents({
      topicId,
      sinceSeq: events.at(-1)?.seq ?? 0,
      limit: TOPIC_READ_MAX_LIMIT
    })
    if (page.length > 0) {
      if (events === previous) {
        events = previous.length ? previous.concat(page) : page
      } else {
        events.push(...page)
      }
    }
    if (page.length < TOPIC_READ_MAX_LIMIT) {
      return events
    }
  }
}

export async function readTopicPane(
  topicId: string,
  previous: TopicEventRecord[] = [],
  linked?: TopicGetResult
): Promise<TopicPaneData | null> {
  const [detail, events, digest] = await Promise.all([
    linked ?? getTopic({ topicId }),
    readEvents(topicId, previous),
    getTopicDigest({ topicId }).catch(() => null)
  ])
  return detail ? { ...detail, events, digest } : null
}

function wakeSkipped(reason: TopicWakeSkip): string {
  switch (reason) {
    case 'offline':
      return translate('topics.wake.offline', 'The member is offline. Retry when they reconnect.')
    case 'unreachable':
      return translate(
        'topics.wake.unreachable',
        'Could not reach the member. The wake is still pending.'
      )
    case 'muted':
      return translate('topics.wake.muted', 'The member is muted.')
    case 'paused':
      return translate('topics.wake.paused', 'Post a message to resume wakes.')
    case 'archived':
      return translate('topics.wake.archived', 'This topic has been archived.')
    case 'not-wakeable':
      return translate('topics.wake.disabled', 'This member cannot be woken.')
  }
}

export type TopicPaneChange = {
  /** Preserve the committed change even if a subsequent read fails. */
  committed: () => TopicPaneData
  warning?: string
  linked?: TopicGetResult
}

export async function changeTopic(
  data: TopicPaneData,
  action: TopicPaneAction
): Promise<TopicPaneChange> {
  const topicId = data.topic.id
  switch (action.kind) {
    case 'post': {
      const post = await postTopicEvent({ topicId, ...action.payload })
      return {
        committed: () => ({
          ...data,
          topic: {
            ...data.topic,
            wakesPaused: post.paused,
            wakesSpent: post.wakes.filter((wake) => wake.woken).length
          },
          events: [...data.events, post.event],
          digest: null
        }),
        warning: post.itemSyncError
          ? translate(
              'topics.item.queued',
              'Post saved. Item progress will sync with the next decision or artifact.'
            )
          : undefined
      }
    }
    case 'archive': {
      const { topic, event } = await archiveTopic({ topicId })
      return {
        committed: () => ({ ...data, topic, events: [...data.events, event], digest: null })
      }
    }
    case 'notifications': {
      const member = await callBotRpc<TopicMemberRecord>(
        ownBotHost(),
        'topic.members.notifications',
        {
          topicId,
          participantId: action.participantId,
          notificationMode: action.notificationMode
        } satisfies TopicNotificationInput
      )
      return {
        committed: () => ({
          ...data,
          members: data.members.map((current) =>
            current.participantId === member.participantId ? member : current
          )
        })
      }
    }
    case 'retry': {
      const wake = await callBotRpc<TopicWakeOutcome>(ownBotHost(), 'topic.wakes.retry', {
        topicId,
        participantId: action.participantId
      } satisfies TopicMemberTarget)
      return { committed: () => data, warning: wake.woken ? undefined : wakeSkipped(wake.reason) }
    }
    case 'item': {
      const params: TopicItemLinkInput =
        action.action === 'link'
          ? { topicId, action: 'link', itemUid: action.itemUid }
          : { topicId, action: action.action }
      const linked = await callBotRpc<TopicGetResult>(ownBotHost(), 'topic.item.link', params)
      return { committed: () => ({ ...linked, events: data.events, digest: data.digest }), linked }
    }
  }
}
