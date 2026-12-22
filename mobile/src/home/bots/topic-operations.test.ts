import { expect, it } from 'vitest'
import { TopicReadParams, type TopicSummary } from '../../../../src/shared/topics/topic-schema'
import { makeClient } from '../../session/mobile-session-bot.test-fixture'
import { scopeRpcClientToExecutionHost } from '../../worktree/execution-hosts/execution-host-scoped-rpc-client'
import { listPhoneTopics, readPhoneTopic, readTopicPage } from './topic-operations'

const date = '2026-05-05T10:00:00Z'
const topic: TopicSummary = {
  id: 'thread',
  ownerBotId: 'lead',
  title: 'Release',
  latestSeq: 52,
  unreadCount: 5,
  status: 'active',
  wakesSpent: 0,
  wakesPaused: false,
  createdAt: date,
  updatedAt: date
}

it.each([
  ['method_not_found', 'Unknown method'],
  ['forbidden', 'Unavailable'],
  ['unsupported', 'Method not available to mobile clients']
])('allows the group fallback for an older host (%s)', async (code, message) => {
  const client = makeClient(async () => ({ id: '1', ok: false, error: { code, message } }))
  expect(await listPhoneTopics(client, topic.ownerBotId)).toBeNull()
})

it('keeps network interruptions and incompatible replies distinct from an unsupported host', async () => {
  const offline = new Error('connection lost')
  const disconnected = makeClient(async () => {
    throw offline
  })
  await expect(listPhoneTopics(disconnected, topic.ownerBotId)).rejects.toBe(offline)
  const malformed = makeClient(async () => ({
    id: '1',
    ok: true,
    result: [{ ...topic, latestSeq: '52' }]
  }))
  await expect(listPhoneTopics(malformed, topic.ownerBotId)).rejects.toThrow()
})

it('keeps newer posts across page boundaries on the selected server, including a stale list cursor', async () => {
  let latest = 54
  const paired = makeClient(async (method, params, options) => {
    const reached = options?.envelope?.executionHost === 'runtime:build'
    if (!reached) {
      return { id: '1', ok: true, result: [] }
    }
    const reply = (result: unknown) => ({ id: '1', ok: true as const, result })
    if (method === 'topic.list') {
      return reply([topic, { ...topic, id: 'unrelated', ownerBotId: 'other' }])
    }
    if (method === 'topic.get') {
      return reply({ topic, members: [] })
    }
    if (method === 'topic.digest') {
      return reply({ topicId: topic.id, members: [], waitingOnYou: [], openQuestions: [] })
    }
    const { sinceSeq = 51, limit = 50 } = TopicReadParams.parse(params)
    return reply({
      events: Array.from({ length: Math.min(limit, latest - sinceSeq) }, (_, index) => {
        const seq = sinceSeq + index + 1
        return {
          id: `post-${seq}`,
          topicId: topic.id,
          authorKind: 'bot',
          authorId: 'lead',
          kind: 'note',
          seq,
          digest: 'Report',
          body: '',
          mentions: [],
          artifacts: [],
          createdAt: date
        }
      })
    })
  })
  const server = scopeRpcClientToExecutionHost(paired, 'runtime:build')
  expect(await listPhoneTopics(server, 'lead')).toEqual([topic])
  const signal = new AbortController().signal
  const initial = await readPhoneTopic(server, topic, undefined, signal, true)
  latest = 56
  const refreshed = await readPhoneTopic(server, topic, initial, signal, false)
  expect(refreshed.events.map(({ seq }) => seq)).toEqual(
    Array.from({ length: 54 }, (_, i) => i + 3)
  )
})

it.each([
  { topicId: 'other', seq: 5 },
  { topicId: 'thread', seq: 6 }
])('rejects a page that could skip or mix messages %o', async (row) => {
  const client = makeClient(async () => ({
    id: '1',
    ok: true,
    result: {
      events: [
        {
          ...row,
          id: 'event',
          authorKind: 'bot',
          authorId: 'lead',
          kind: 'note',
          digest: 'Report',
          body: '',
          mentions: [],
          artifacts: [],
          createdAt: date
        }
      ]
    }
  }))
  await expect(readTopicPage(client, topic.id, 4, 1)).rejects.toThrow('Unexpected topic page')
})
