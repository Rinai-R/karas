import type {
  TopicEventKind,
  TopicEventRecord,
  TopicMemberRecord,
  TopicParticipantKind,
  TopicRecord,
  TopicStatus,
  TopicSummary
} from '../../shared/topics/topic-schema'

type TopicGetResult = {
  topic: TopicRecord
  members: TopicMemberRecord[]
}

type TopicPostResult = {
  event: TopicEventRecord
  wakes: readonly unknown[]
}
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
    const participantId = getOptionalStringFlag(flags, 'participant')
    const status = parseTopicStatus(getOptionalStringFlag(flags, 'status'))
    const response = await client.call<TopicSummary[]>('topic.list', {
      ...(ownerBotId ? { ownerBotId } : {}),
      ...(participantId ? { participantId } : {}),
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
          (m) => `  - ${m.participantKind}:${m.participantId}@${m.hostId} (wakeable=${m.wakeable})`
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
    const wakeable = parseOptionalBool(getOptionalStringFlag(flags, 'wakeable'), '--wakeable')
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

  'topic post': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const authorKind = parseParticipantKind(
      getRequiredStringFlag(flags, 'author-kind'),
      '--author-kind'
    )
    const authorId = getRequiredStringFlag(flags, 'author')
    const digest = getRequiredStringFlag(flags, 'digest')
    const body = getRequiredStringFlag(flags, 'body')
    const kind = parseEventKind(getOptionalStringFlag(flags, 'kind'))
    const mentionsRaw = getOptionalStringFlag(flags, 'mentions')
    const mentions = mentionsRaw
      ? mentionsRaw
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean)
      : []
    const clientMessageId = getOptionalStringFlag(flags, 'client-message-id')
    const response = await client.call<TopicPostResult>('topic.post', {
      topicId,
      authorKind,
      authorId,
      kind,
      digest,
      body,
      mentions,
      ...(clientMessageId ? { clientMessageId } : {})
    })
    printResult(
      response,
      json,
      (res) =>
        `#${res.event.seq} [${res.event.kind}] ${res.event.digest} (wakes: ${res.wakes.length})`
    )
  },

  'topic read': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const participantId = getRequiredStringFlag(flags, 'participant')
    const sinceRaw = getOptionalStringFlag(flags, 'since')
    const sinceSeq = sinceRaw !== undefined ? Number.parseInt(sinceRaw, 10) : undefined
    if (sinceSeq !== undefined && (!Number.isInteger(sinceSeq) || sinceSeq < 0)) {
      throw new RuntimeClientError('invalid_argument', '--since must be a non-negative integer')
    }
    const limit = getOptionalPositiveIntegerFlag(flags, 'limit')
    const response = await client.call<TopicEventRecord[]>('topic.read', {
      topicId,
      participantId,
      ...(sinceSeq !== undefined ? { sinceSeq } : {}),
      ...(limit !== undefined ? { limit } : {})
    })
    printResult(response, json, (events) =>
      events.length === 0
        ? 'No unread events.'
        : events
            .map(
              (e) => `#${e.seq} [${e.kind}] ${e.authorKind}:${e.authorId} — ${e.digest}\n${e.body}`
            )
            .join('\n\n')
    )
  },

  'topic archive': async ({ client, flags, json }) => {
    const topicId = getRequiredStringFlag(flags, 'topicId')
    const summary = getRequiredStringFlag(flags, 'summary')
    const authorId = getRequiredStringFlag(flags, 'author')
    const response = await client.call<{ topic: TopicRecord; event: TopicEventRecord }>(
      'topic.archive',
      { topicId, summary, authorId }
    )
    printResult(response, json, (res) => `Archived ${res.topic.id} (#${res.event.seq})`)
  }
}
