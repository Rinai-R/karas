import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { TopicEventRecord, TopicMemberRecord } from '../../../../../shared/topics/topic-schema'
import { deliverTopicWake, type TopicWakeRuntime } from './topic-wake-delivery'

type Reach = 'reachable' | 'ended' | 'other-host' | 'unverifiable'

const seams = vi.hoisted(() => {
  const initial: { storeOpen: boolean; reach: Reach; botRouted: boolean } = {
    storeOpen: false,
    reach: 'reachable',
    botRouted: true
  }
  return initial
})

vi.mock('../../../orchestration/addressing/orchestration-party', () => ({
  resolveOrchestrationParty: (address: string) =>
    address.startsWith('karas_session_id:')
      ? { address, terminalHandle: null, paneKey: null, orcaSessionId: address.slice(16) }
      : { address, terminalHandle: address, paneKey: null, orcaSessionId: null }
}))
vi.mock('../../../orchestration/addressing/session-lineage/structured-session-lineage', () => ({
  readAgentSessionRecordStore: () => (seams.storeOpen ? {} : null)
}))
vi.mock('../../../orchestration/mailbox/routing/structured-session-mail-address', () => ({
  lookupOrcaAgentSession: () => ({ kind: 'found', record: {} }),
  structuredSessionMailReach: () => ({ kind: seams.reach })
}))
vi.mock('../orchestration/messaging/bot-chat-address', () => ({
  routeBotMail: async () => (seams.botRouted ? { receipt: {} } : { to: 'bot:gone' })
}))

const event: TopicEventRecord = {
  id: 'tev_1',
  topicId: 'topic_1',
  seq: 3,
  authorKind: 'human',
  authorId: 'human:owner',
  kind: 'note',
  digest: 'Look',
  body: '',
  mentions: [],
  artifacts: [],
  createdAt: '2026-12-17T00:00:00.000Z'
}
const mail = { subject: 'Mentioned', body: 'Read it' }

function member(participantKind: TopicMemberRecord['participantKind'], participantId: string) {
  return {
    topicId: 'topic_1',
    participantKind,
    hostId: 'local',
    participantId,
    wakeable: true,
    lastReadSeq: 0,
    lastNotifiedSeq: 0,
    announcedSeq: 0,
    joinedAt: '2026-12-17T00:00:00.000Z'
  }
}

let stored: string[]
let notified: string[]
let runtime: TopicWakeRuntime

beforeEach(() => {
  seams.storeOpen = false
  seams.reach = 'reachable'
  seams.botRouted = true
  stored = []
  notified = []
  const fakeRuntime = {
    ensureStructuredAgentSessionHost: async () => {
      seams.storeOpen = true
    },
    getOrchestrationDb: () => ({
      insertMessage: (message: { to: string }) => {
        stored.push(message.to)
      }
    }),
    getLiveTerminalPaneKey: (handle: string) => (handle === 'term_live' ? 'tab:1' : undefined),
    notifyMessageArrived: (to: string) => {
      notified.push(to)
    }
  }
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: deliverTopicWake touches only these four runtime members on these paths; the bot path's runtime goes to the mocked routeBotMail.
  runtime = fakeRuntime as unknown as TopicWakeRuntime
})

describe('delivering a Topic wake', () => {
  it('opens the session host first, then mails a session whose run is live here', async () => {
    const session = member('worker', 'karas_session_id:abc')
    expect(await deliverTopicWake(runtime, event, session, mail)).toBe(true)
    expect(stored).toEqual(['karas_session_id:abc'])
    expect(notified).toEqual(['karas_session_id:abc'])
  })

  it.each(['ended', 'other-host', 'unverifiable'] as const)(
    'stores nothing for a %s session',
    async (reach) => {
      seams.reach = reach
      expect(
        await deliverTopicWake(runtime, event, member('worker', 'karas_session_id:abc'), mail)
      ).toBe(false)
      expect(stored).toEqual([])
      expect(notified).toEqual([])
    }
  )

  it('mails a live terminal and stores nothing for a dead one', async () => {
    expect(await deliverTopicWake(runtime, event, member('worker', 'term_live'), mail)).toBe(true)
    expect(await deliverTopicWake(runtime, event, member('worker', 'term_dead'), mail)).toBe(false)
    expect(stored).toEqual(['term_live'])
  })

  it('wakes a bot through its mail route, false when it reaches none', async () => {
    expect(await deliverTopicWake(runtime, event, member('bot', 'bot-lead'), mail)).toBe(true)
    seams.botRouted = false
    expect(await deliverTopicWake(runtime, event, member('bot', 'bot-lead'), mail)).toBe(false)
    expect(stored).toEqual([])
  })
})
