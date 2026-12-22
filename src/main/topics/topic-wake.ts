import {
  TOPIC_WAKE_UNREAD_LINES,
  type TopicEventRecord,
  type TopicMemberRecord,
  type TopicMemberTarget,
  type TopicRecord,
  type TopicWakeFailure,
  type TopicWakeOutcome
} from '../../shared/topics/topic-schema'
import { OrchestrationError } from '../runtime/orchestration/orchestration-error'
import type { TopicStore } from './topic-store'
import { TopicWakeLedger, type TopicUnreadHeadlines } from './topic-wake-ledger'

export type TopicWakeMail = { subject: string; body: string }
export type TopicWakeDelivery = (
  member: TopicMemberRecord,
  mail: TopicWakeMail,
  event: TopicEventRecord
) => Promise<boolean | TopicWakeFailure>

function headline(event: TopicEventRecord): string {
  return `#${event.seq} ${event.authorId}: ${event.digest}`
}

export function topicWakeMail(
  topic: TopicRecord,
  event: TopicEventRecord,
  unread: TopicUnreadHeadlines,
  earlier: readonly TopicEventRecord[] = [],
  remote = false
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
      ...earlier.map((e) => `- ${headline(e)}`),
      earlier.length ? headline(event) : event.digest,
      ...(event.body.trim() && event.body.trim() !== event.digest.trim() ? ['', event.body] : []),
      ...unreadLines,
      '',
      ...(remote
        ? [`Topic ${topic.id} is on the sending computer.`]
        : [
            `Read more: karas topic read ${topic.id}`,
            `Post back only what others need from you (a conclusion, a blocker, a question, a decision, an artifact); keep the work in your own session: karas topic post ${topic.id} --digest <one line> [--body <text>]${event.kind === 'question' ? ` (a decision on this: --resolves ${event.seq})` : ''}`
          ])
    ].join('\n')
  }
}

type Batch = {
  member: TopicMemberRecord
  firstSeq: number
  event: TopicEventRecord
  promise: Promise<TopicWakeOutcome>
}

// RPC calls construct new stores over the same profile database.
const windows = new WeakMap<TopicStore['database'], Map<string, Batch>>()
const retries = new WeakMap<TopicStore['database'], Map<string, Promise<TopicWakeOutcome>>>()
const WINDOW_MS = 500

async function sendBatch(
  store: TopicStore,
  { member, firstSeq, event }: Pick<Batch, 'member' | 'firstSeq' | 'event'>,
  deliver: TopicWakeDelivery
): Promise<TopicWakeOutcome> {
  const { topicId, participantId } = member
  const topic = store.getTopic(topicId)
  if (topic?.status !== 'active') {
    return { participantId, woken: false, reason: 'archived' }
  }
  const current = store.getMember(topicId, participantId)
  if (
    !current?.wakeable ||
    current.hostId !== member.hostId ||
    current.participantKind !== member.participantKind
  ) {
    return { participantId, woken: false, reason: 'not-wakeable' }
  }
  if (current.notificationMode === 'muted') {
    return { participantId, woken: false, reason: 'muted' }
  }
  const ledger = new TopicWakeLedger(store.database)
  const reservation = ledger.reserve(topicId)
  if (reservation === null) {
    return { participantId, woken: false, reason: 'paused' }
  }
  const unread = ledger.unreadHeadlines(topicId, participantId, firstSeq, TOPIC_WAKE_UNREAD_LINES)
  const earlier = ledger.increment(topicId, firstSeq, event.seq)
  const mail = topicWakeMail(topic, event, unread, earlier, member.hostId !== 'local')
  const result = await deliver(current, mail, event).catch(() => false)
  if (result !== true) {
    ledger.refund(topicId, reservation)
  }
  const target = store.getMember(topicId, participantId)
  const sameTarget =
    target?.hostId === member.hostId && target.participantKind === member.participantKind
  if (result === true) {
    if (sameTarget) {
      ledger.markNotified(topicId, participantId, event.seq)
    }
    return { participantId, woken: true }
  }
  const reason = result === 'offline' ? 'offline' : 'unreachable'
  if (
    sameTarget &&
    target.wakeable &&
    target.notificationMode !== 'muted' &&
    member.hostId !== 'local' &&
    store.getTopic(topicId)?.status === 'active'
  ) {
    ledger.defer(member, firstSeq, event.seq, reason)
    return { participantId, woken: false, reason, retryable: true }
  }
  return { participantId, woken: false, reason }
}

function schedule(
  store: TopicStore,
  member: TopicMemberRecord,
  event: TopicEventRecord,
  deliver: TopicWakeDelivery
): Promise<TopicWakeOutcome> {
  const batches = windows.get(store.database) ?? new Map<string, Batch>()
  windows.set(store.database, batches)
  const key = JSON.stringify([
    event.topicId,
    member.hostId,
    member.participantKind,
    member.participantId
  ])
  const batch = batches.get(key)
  if (batch) {
    batch.firstSeq = Math.min(batch.firstSeq, event.seq)
    if (event.seq > batch.event.seq) {
      batch.event = event
    }
    return batch.promise
  }
  const { promise, resolve, reject } = Promise.withResolvers<TopicWakeOutcome>()
  const next = { member, firstSeq: event.seq, event, promise }
  batches.set(key, next)
  setTimeout(() => {
    batches.delete(key)
    void sendBatch(store, next, deliver).then(resolve, reject)
  }, WINDOW_MS)
  return promise
}

export async function wakeTopicMembers(
  store: TopicStore,
  event: TopicEventRecord,
  deliver: TopicWakeDelivery
): Promise<{ wakes: TopicWakeOutcome[]; paused: boolean }> {
  const results: Promise<TopicWakeOutcome>[] = []
  for (const participantId of event.mentions) {
    const member = store.getMember(event.topicId, participantId)
    if (!member || participantId === event.authorId || member.lastNotifiedSeq >= event.seq) {
      continue
    }
    if (!member.wakeable || member.notificationMode === 'muted') {
      results.push(
        Promise.resolve<TopicWakeOutcome>({
          participantId,
          woken: false,
          reason: member.wakeable ? 'muted' : 'not-wakeable'
        })
      )
    } else {
      results.push(schedule(store, member, event, deliver))
    }
  }
  const wakes = await Promise.all(results)
  return { wakes, paused: store.getTopic(event.topicId)?.wakesPaused === true }
}

export async function retryTopicWake(
  store: TopicStore,
  target: TopicMemberTarget,
  deliver: TopicWakeDelivery
): Promise<TopicWakeOutcome> {
  const { topicId, participantId } = target
  const member = store.getMember(topicId, participantId)
  const seq = member?.pendingWake?.seq
  const event = seq && store.views.eventAt(topicId, seq)
  if (!member || !event) {
    throw new OrchestrationError('not_found', 'No pending wake for this member.', {
      effectsApplied: false
    })
  }
  const active = retries.get(store.database) ?? new Map<string, Promise<TopicWakeOutcome>>()
  retries.set(store.database, active)
  const key = JSON.stringify([event.id, participantId])
  const existing = active.get(key)
  if (existing) {
    return existing
  }
  const firstSeq = new TopicWakeLedger(store.database).firstPendingSeq(target, event.seq)
  const sending = sendBatch(store, { member, event, firstSeq }, deliver).finally(() =>
    active.delete(key)
  )
  active.set(key, sending)
  return sending
}
