import {
  TOPIC_WAKE_UNREAD_LINES,
  type TopicEventRecord,
  type TopicMemberRecord,
  type TopicRecord,
  type TopicWakeOutcome
} from '../../shared/topics/topic-schema'
import type { TopicStore } from './topic-store'
import { TopicWakeLedger, type TopicUnreadHeadlines } from './topic-wake-ledger'

/** Members on this computer; others are reached once Topics cross machines. */
const LOCAL_HOST_ID = 'local'

export type TopicWakeMail = { subject: string; body: string }

/** Sends one wake; false when the member could not be reached. */
export type TopicWakeDelivery = (member: TopicMemberRecord, mail: TopicWakeMail) => Promise<boolean>

function headline(event: TopicEventRecord): string {
  return `#${event.seq} ${event.authorId}: ${event.digest}`
}

/** The wake a mentioned member gets: the post that names it, a few unread headlines before it, and
 *  how to read the rest. Built when it is sent, from the Topic as it is then. */
export function topicWakeMail(
  topic: TopicRecord,
  event: TopicEventRecord,
  unread: TopicUnreadHeadlines
): TopicWakeMail {
  const skipped = unread.total - unread.latest.length
  const unreadLines =
    unread.total === 0
      ? []
      : [
          '',
          `Unread before this (${unread.total}):`,
          ...(skipped > 0 ? [`… ${skipped} earlier not shown`] : []),
          ...unread.latest.map((e) => `- ${headline(e)}`)
        ]
  return {
    subject: `${event.authorId} mentioned you in "${topic.title}"`,
    body: [
      `${event.authorId} mentioned you in Topic "${topic.title}" (#${event.seq}, ${event.kind}):`,
      event.digest,
      ...(event.body.trim() && event.body.trim() !== event.digest.trim() ? ['', event.body] : []),
      ...unreadLines,
      '',
      `Read more: karas topic read ${topic.id}`,
      `Post back only what others need from you (a conclusion, a blocker, a question, a decision, an artifact); keep the work in your own session: karas topic post ${topic.id} --digest <one line> [--body <text>]${event.kind === 'question' ? ` (a decision on this: --resolves ${event.seq})` : ''}`
    ].join('\n')
  }
}

/** Wakes the members a post mentions. A post without mentions wakes nobody; each wake draws on the
 *  Topic's budget, and one that cannot be delivered is refunded and leaves the member un-notified. */
export async function wakeTopicMembers(
  store: TopicStore,
  event: TopicEventRecord,
  deliver: TopicWakeDelivery
): Promise<{ wakes: TopicWakeOutcome[]; paused: boolean }> {
  const ledger = new TopicWakeLedger(store.database)
  const wakes: TopicWakeOutcome[] = []
  let paused = false
  for (const participantId of event.mentions) {
    const member = store.getMember(event.topicId, participantId)
    // Never wake the author, or anyone this post already woke.
    if (!member || participantId === event.authorId || member.lastNotifiedSeq >= event.seq) {
      continue
    }
    if (!member.wakeable) {
      wakes.push({ participantId, woken: false, reason: 'not-wakeable' })
      continue
    }
    if (member.hostId !== LOCAL_HOST_ID) {
      wakes.push({ participantId, woken: false, reason: 'remote-host' })
      continue
    }
    if (paused || !ledger.reserve(event.topicId)) {
      paused = true
      wakes.push({ participantId, woken: false, reason: 'paused' })
      continue
    }
    const topic = store.getTopic(event.topicId)!
    const unread = ledger.unreadHeadlines(
      event.topicId,
      participantId,
      event.seq,
      TOPIC_WAKE_UNREAD_LINES
    )
    const delivered = await deliver(member, topicWakeMail(topic, event, unread)).catch(() => false)
    if (delivered) {
      ledger.markNotified(event.topicId, participantId, event.seq)
      wakes.push({ participantId, woken: true })
    } else {
      ledger.refund(event.topicId)
      wakes.push({ participantId, woken: false, reason: 'unreachable' })
    }
  }
  return { wakes, paused }
}
