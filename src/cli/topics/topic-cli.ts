import type {
  TopicArchiveResult,
  TopicDigest,
  TopicEventKind,
  TopicGetResult,
  TopicMemberRecord,
  TopicParticipantKind,
  TopicPostResult,
  TopicReadResult,
  TopicRecord,
  TopicStatus,
  TopicStatusResult,
  TopicSummary,
  TopicWakeOutcome
} from '../../shared/topics/topic-schema'
import type { CommandHandler } from '../dispatch/dispatch'
import {
  getOptionalPositiveIntegerFlag,
  getOptionalStringFlag,
  getRequiredStringFlag
} from '../arguments/flags'
import { printResult } from '../output/command-result-output'
import { RuntimeClientError } from '../runtime/connection/types'

function parseParticipantKind(value: string, flag: string): TopicParticipantKind {
  if (value === 'human' || value === 'bot' || value === 'worker') {
    return value
  }
  throw new RuntimeClientError('invalid_argument', `${flag} must be human, bot, or worker`)
}

function parseEventKind(value: string | undefined): TopicEventKind {
  if (!value) {
    return 'note'
  }
  if (
    value === 'note' ||
    value === 'artifact' ||
    value === 'question' ||
    value === 'decision' ||
    value === 'summary'
  ) {
    return value
  }
  throw new RuntimeClientError(
    'invalid_argument',
    '--kind must be note, artifact, question, decision, or summary'
  )
}

function parseTopicStatus(value: string | undefined): TopicStatus | undefined {
  if (!value) {
    return undefined
  }
  if (value === 'active' || value === 'archived') {
    return value
  }
  throw new RuntimeClientError('invalid_argument', '--status must be active or archived')
}

/** A status note an agent gets with its own Topic calls; printed last so the result reads first. */
function withNote(text: string, note: string | undefined): string {
  return note ? `${text}\n\n${note}` : text
}

function parseOptionalSeq(value: string | undefined, flag: string): number | undefined {
  if (value === undefined) {
    return undefined
  }
  const seq = Number.parseInt(value, 10)
  if (!Number.isInteger(seq) || seq < 1 || String(seq) !== value.trim()) {
    throw new RuntimeClientError('invalid_argument', `${flag} must be a post number like 3`)
  }
  return seq
}

function parseOptionalBool(value: string | undefined, flag: string): boolean | undefined {
  if (value === undefined) {
    return undefined
  }
  if (value === 'true') {
    return true
  }
  if (value === 'false') {
    return false
  }
  throw new RuntimeClientError('invalid_argument', `${flag} must be true or false`)
}

export const TOPIC_HANDLERS: Record<string, CommandHandler> = {
  'topic create': async ({ client, flags, json }) => {
    const ownerBotId = getRequiredStringFlag(flags, 'owner')
    const title = getRequiredStringFlag(flags, 'title')
    const itemUid = getOptionalStringFlag(flags, 'item')
    const response = await client.call<TopicRecord>('topic.create', {
      ownerBotId,
      title,
      ...(itemUid ? { itemUid } : {})
    })
    printResult(response, json, (topic) => `${topic.id}  ${topic.title}  [${topic.status}]`)
  },

  'topic list': async ({ client, flags, json }) => {
    const ownerBotId = getOptionalStringFlag(flags, 'owner')
    const status = parseTopicStatus(getOptionalStringFlag(flags, 'status'))
    const response = await client.call<TopicSummary[]>('topic.list', {
      ...(ownerBotId ? { ownerBotId } : {}),
      ...(status ? { status } : {})
    })
    printResult(response, json, (items) =>
      items.length === 0
        ? 'No topics.'
        : items.map((t) => `${t.id}  [${t.status}]  unread:${t.unreadCount}  ${t.title}`).join('\n')
    )
  },

  'topic get': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const response = await client.call<TopicGetResult | null>('topic.get', { topicId })
    printResult(response, json, (detail) => {
      if (!detail) {
        return `Topic ${topicId} not found.`
      }
      const members = detail.members
        .map(
          (m) =>
            `  - ${m.participantKind}:${m.participantId}@${m.hostId} (wakeable=${m.wakeable}, notifications=${m.notificationMode ?? 'mentions'})${m.pendingWake ? ` · #${m.pendingWake.seq} ${m.pendingWake.reason}, retry pending` : ''}`
        )
        .join('\n')
      return `${detail.topic.id}  ${detail.topic.title}  [${detail.topic.status}]\n${members}`
    })
  },

  'topic add-member': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const participantKind = parseParticipantKind(getRequiredStringFlag(flags, 'kind'), '--kind')
    const hostId = getRequiredStringFlag(flags, 'host')
    const participantId = getRequiredStringFlag(flags, 'participant')
    const roleLabel = getOptionalStringFlag(flags, 'role')
    // A bare `--wakeable` reads as true; absent leaves the member unwoken.
    const wakeableFlag = flags.get('wakeable')
    const wakeable =
      wakeableFlag === true
        ? true
        : parseOptionalBool(getOptionalStringFlag(flags, 'wakeable'), '--wakeable')
    const response = await client.call<TopicMemberRecord>('topic.members.add', {
      topicId,
      participantKind,
      hostId,
      participantId,
      ...(roleLabel ? { roleLabel } : {}),
      ...(wakeable !== undefined ? { wakeable } : {})
    })
    printResult(
      response,
      json,
      (m) => `Added ${m.participantKind}:${m.participantId}@${m.hostId} (wakeable=${m.wakeable})`
    )
  },

  'topic notifications': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const participantId = getRequiredStringFlag(flags, 'participant')
    const notificationMode = getRequiredStringFlag(flags, 'mode')
    if (notificationMode !== 'mentions' && notificationMode !== 'muted') {
      throw new RuntimeClientError('invalid_argument', '--mode must be mentions or muted')
    }
    const response = await client.call<TopicMemberRecord>('topic.members.notifications', {
      topicId,
      participantId,
      notificationMode
    })
    printResult(response, json, (m) => `${m.participantId} · ${m.notificationMode}`)
  },

  'topic retry-wake': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const participantId = getRequiredStringFlag(flags, 'participant')
    const response = await client.call<TopicWakeOutcome>('topic.wakes.retry', {
      topicId,
      participantId
    })
    printResult(response, json, (w) =>
      w.woken ? `Woke: ${w.participantId}` : `Not woken: ${w.participantId} (${w.reason})`
    )
  },

  'topic post': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const digest = getRequiredStringFlag(flags, 'digest')
    const body = getOptionalStringFlag(flags, 'body') ?? ''
    const kind = parseEventKind(getOptionalStringFlag(flags, 'kind'))
    const mentionsRaw = getOptionalStringFlag(flags, 'mentions')
    const mentions = mentionsRaw
      ? mentionsRaw
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean)
      : []
    const clientMessageId = getOptionalStringFlag(flags, 'client-message-id')
    const resolvesSeq = parseOptionalSeq(getOptionalStringFlag(flags, 'resolves'), '--resolves')
    const response = await client.call<TopicPostResult>('topic.post', {
      topicId,
      kind: resolvesSeq !== undefined && !getOptionalStringFlag(flags, 'kind') ? 'decision' : kind,
      digest,
      body,
      mentions,
      ...(resolvesSeq !== undefined ? { resolvesSeq } : {}),
      ...(clientMessageId ? { clientMessageId } : {})
    })
    printResult(response, json, (res) => {
      const woken = res.wakes.filter((w) => w.woken).map((w) => w.participantId)
      const skipped = res.wakes.flatMap((w) =>
        w.woken ? [] : [`${w.participantId} (${w.reason})`]
      )
      return withNote(
        [
          `#${res.event.seq} [${res.event.kind}] ${res.event.digest}`,
          ...(woken.length > 0 ? [`Woke: ${woken.join(', ')}`] : []),
          ...(skipped.length > 0 ? [`Not woken: ${skipped.join(', ')}`] : []),
          ...(res.itemSyncError ? [res.itemSyncError] : []),
          ...(res.paused ? ['Wake budget used up; the Topic is paused until the owner posts.'] : [])
        ].join('\n'),
        res.note
      )
    })
  },

  'topic read': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const sinceRaw = getOptionalStringFlag(flags, 'since')
    const sinceSeq = sinceRaw !== undefined ? Number.parseInt(sinceRaw, 10) : undefined
    if (sinceSeq !== undefined && (!Number.isInteger(sinceSeq) || sinceSeq < 0)) {
      throw new RuntimeClientError('invalid_argument', '--since must be a non-negative integer')
    }
    const limit = getOptionalPositiveIntegerFlag(flags, 'limit')
    const response = await client.call<TopicReadResult>('topic.read', {
      topicId,
      ...(sinceSeq !== undefined ? { sinceSeq } : {}),
      ...(limit !== undefined ? { limit } : {})
    })
    printResult(response, json, ({ events, note }) =>
      withNote(
        events.length === 0
          ? sinceSeq === undefined
            ? 'No unread events.'
            : 'No events after that.'
          : events
              .map((e) => {
                const settles = e.resolvesSeq !== undefined ? ` (settles #${e.resolvesSeq})` : ''
                const files = e.artifacts.length > 0 ? `\nFiles: ${e.artifacts.join(', ')}` : ''
                return `#${e.seq} [${e.kind}]${settles} ${e.authorKind}:${e.authorId} — ${e.digest}${e.body ? `\n${e.body}` : ''}${files}`
              })
              .join('\n\n'),
        note
      )
    )
  },

  'topic status': async ({ client, json }) => {
    const response = await client.call<TopicStatusResult>('topic.status', {})
    printResult(response, json, ({ participantId, topics }) =>
      topics.length === 0
        ? `${participantId} is in no active Topics.`
        : topics
            .map((t) =>
              [
                `${t.topicId}  ${t.title}  unread:${t.unreadCount}${t.unreadMentions > 0 ? ` (@you ${t.unreadMentions})` : ''}`,
                ...t.newDecisions.map((d) => `  decided #${d.seq}: ${d.digest}`),
                ...t.openQuestions.map(
                  (q) => `  open #${q.seq}${q.asksYou ? ' (asks you)' : ''}: ${q.digest}`
                )
              ].join('\n')
            )
            .join('\n')
    )
  },

  'topic digest': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const response = await client.call<TopicDigest>('topic.digest', { topicId })
    printResult(response, json, (d) =>
      [
        `Open questions: ${d.openQuestions.length}`,
        ...d.openQuestions.map((q) => `  #${q.seq} ${q.authorId}: ${q.digest}`),
        `Decisions: ${d.decisions.length}`,
        ...d.decisions.map(
          (x) =>
            `  #${x.seq}${x.resolvesSeq !== undefined ? ` (settles #${x.resolvesSeq})` : ''}: ${x.digest}`
        ),
        `Artifacts: ${d.artifacts.length}`,
        ...d.artifacts.map((a) => `  ${a.path} (#${a.seq}, ${a.authorId})`),
        `Waiting on the person: ${d.waitingOnYou.length}`,
        ...d.waitingOnYou.map((w) => `  ${w.participantId} ${w.kind}: ${w.title}`)
      ].join('\n')
    )
  },

  'topic archive': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const summary = getOptionalStringFlag(flags, 'summary')
    const response = await client.call<TopicArchiveResult>('topic.archive', { topicId, summary })
    printResult(
      response,
      json,
      (res) => `Archived ${res.topic.id} (#${res.event.seq})\n\n${res.event.body}`
    )
  }
}
