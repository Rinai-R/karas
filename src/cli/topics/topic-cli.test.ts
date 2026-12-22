import { afterEach, expect, it, vi } from 'vitest'
import { RuntimeClient } from '../runtime/client'
import { OrchestrationRequestEvidence } from '../orchestration/identity/orchestration-compatibility-envelope'
import { TOPIC_HANDLERS } from './topic-cli'

afterEach(() => {
  vi.restoreAllMocks()
})

function client(result: unknown) {
  const runtime = new RuntimeClient('/tmp/karas-unused', 1_000, null, null)
  const call = vi.spyOn(runtime, 'call').mockResolvedValue({
    id: 'req_topic',
    ok: true,
    result,
    _meta: { runtimeId: 'rt_test' }
  })
  return { runtime, call }
}

it.each([
  ['bare --wakeable', true, true],
  ['--wakeable false', 'false', false],
  ['no --wakeable', undefined, undefined]
] as const)('add-member with %s sends wakeable=%s', async (_, flag, sent) => {
  const { runtime, call } = client({
    participantKind: 'worker',
    participantId: 'w',
    hostId: 'local',
    wakeable: sent === true
  })
  vi.spyOn(console, 'log').mockImplementation(() => {})
  const flags = new Map<string, string | boolean>([
    ['topicId', 'topic_1'],
    ['kind', 'worker'],
    ['host', 'local'],
    ['participant', 'w']
  ])
  if (flag !== undefined) {
    flags.set('wakeable', flag)
  }
  await TOPIC_HANDLERS['topic add-member']!({ flags, client: runtime, cwd: '/', json: false })
  expect(call.mock.calls[0]?.[1]).toEqual({
    topicId: 'topic_1',
    participantKind: 'worker',
    hostId: 'local',
    participantId: 'w',
    ...(sent === undefined ? {} : { wakeable: sent })
  })
})

it('refuses unknown notification modes instead of silently making a member wakeable', async () => {
  const { runtime } = client({})
  const flags = new Map([
    ['topicId', 'release'],
    ['participant', 'qa'],
    ['mode', 'all']
  ])
  await expect(
    TOPIC_HANDLERS['topic notifications']!({ flags, client: runtime, cwd: '/', json: false })
  ).rejects.toThrow('--mode must be mentions or muted')
})

it('prints who a post woke, who it did not and why, and a pause', async () => {
  const { runtime } = client({
    event: { seq: 4, kind: 'note', digest: 'Ship it' },
    wakes: [
      { participantId: 'bot-lead', woken: true },
      { participantId: 'w-far', woken: false, reason: 'offline' }
    ],
    paused: true
  })
  const log = vi.spyOn(console, 'log').mockImplementation(() => {})
  const flags = new Map<string, string | boolean>([
    ['topicId', 'topic_1'],
    ['digest', 'Ship it'],
    ['body', 'Release is green on every host.'],
    ['mentions', 'bot-lead,w-far']
  ])
  await TOPIC_HANDLERS['topic post']!({ flags, client: runtime, cwd: '/', json: false })
  expect(String(log.mock.calls[0]?.[0]).split('\n')).toEqual([
    '#4 [note] Ship it',
    'Woke: bot-lead',
    'Not woken: w-far (offline)',
    'Wake budget used up; the Topic is paused until the owner posts.'
  ])
})

it('names the calling chat and terminal on Topic posts and reads, and nothing on roster reads', () => {
  const evidence = new OrchestrationRequestEvidence({
    KARAS_AGENT_SESSION_ID: '0b8f2c4e-6a1d-4f3b-9c7e-2d5a8b1f4e6c',
    KARAS_TERMINAL_HANDLE: 'term_w1',
    KARAS_PANE_KEY: 'tab:1',
    KARAS_LAUNCH_TOKEN: 'token'
  })
  const local = { remote: false, mutation: true, requestId: undefined }
  for (const method of [
    'topic.post',
    'topic.archive',
    'topic.read',
    'topic.status',
    'topic.members.notifications',
    'topic.wakes.retry'
  ]) {
    expect(evidence.envelopeFor(method, local).orchestrationCompatibilityEvidence).toMatchObject({
      agentSessionId: '0b8f2c4e-6a1d-4f3b-9c7e-2d5a8b1f4e6c',
      terminalHandle: 'term_w1'
    })
  }
  expect(evidence.envelopeFor('topic.get', local)).toEqual({})
})
