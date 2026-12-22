import type {
  TopicEventRecord,
  TopicMemberRecord,
  TopicMemberTarget,
  TopicRecord,
  TopicWakeFailure,
  TopicWakeOutcome
} from '../../shared/topics/topic-schema'
import { OrchestrationError } from '../runtime/orchestration/orchestration-error'
import type { TopicAccess } from './topic-ops'
import type { TopicUnreadHeadlines } from './topic-wake-ledger'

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

const windows = new WeakMap<object, Map<string, Batch>>()
const retries = new WeakMap<object, Map<string, Promise<TopicWakeOutcome>>>()
const WINDOW_MS = 500

async function sendBatch(
  store: TopicAccess,
  { member, firstSeq, event }: Pick<Batch, 'member' | 'firstSeq' | 'event'>,
  deliver: TopicWakeDelivery
): Promise<TopicWakeOutcome> {
  const prepared = await store.wakes.prepareWake(member, firstSeq, event)
  if ('woken' in prepared) {
    return prepared
  }
  const result = await deliver(prepared.current, prepared.mail, event).catch(() => false)
  return store.wakes.settleWake(member, firstSeq, event.seq, prepared.reservation, result)
}

function schedule(
  store: TopicAccess,
  member: TopicMemberRecord,
  event: TopicEventRecord,
  deliver: TopicWakeDelivery
): Promise<TopicWakeOutcome> {
  const batches = windows.get(store.scope) ?? new Map<string, Batch>()
  windows.set(store.scope, batches)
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
  store: TopicAccess,
  event: TopicEventRecord,
  deliver: TopicWakeDelivery
): Promise<{ wakes: TopicWakeOutcome[]; paused: boolean }> {
  const results: Promise<TopicWakeOutcome>[] = []
  const members = event.mentions.length
    ? await store.views.mentionedMembers(event.topicId, event.mentions)
    : []
  for (const [index, participantId] of event.mentions.entries()) {
    const member = members[index]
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
  return { wakes, paused: (await store.getTopic(event.topicId))?.wakesPaused === true }
}

export async function retryTopicWake(
  store: TopicAccess,
  target: TopicMemberTarget,
  deliver: TopicWakeDelivery
): Promise<TopicWakeOutcome> {
  const pending = await store.wakes.pendingWake(target)
  if (!pending) {
    throw new OrchestrationError('not_found', 'No pending wake for this member.', {
      effectsApplied: false
    })
  }
  const active = retries.get(store.scope) ?? new Map<string, Promise<TopicWakeOutcome>>()
  retries.set(store.scope, active)
  const key = JSON.stringify([pending.event.id, target.participantId])
  const existing = active.get(key)
  if (existing) {
    return existing
  }
  const sending = sendBatch(store, pending, deliver).finally(() => active.delete(key))
  active.set(key, sending)
  return sending
}
