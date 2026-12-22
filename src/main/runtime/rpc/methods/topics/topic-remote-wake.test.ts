import { afterEach, describe, expect, it, vi } from 'vitest'
import { createOrcaSessionId } from '../../../../../shared/agent-session/identity/orca-session-address'
import { setStructuredAgentSessionHost } from '../../../../native-chat/agent-session-wire/host/structured-agent-session-registry'
import { TopicStore } from '../../../../topics/topic-store'
import { createTopicTables } from '../../../orchestration/db/schema/create-topic-tables-sql'
import {
  retryTopicWake,
  wakeTopicMembers,
  type TopicWakeDelivery
} from '../../../../topics/topic-wake'
import { usePairedServerRig } from '../orchestration/federation/paired-server-rig.test-fixture'
import {
  botChat,
  receiveBotHomeMail
} from '../orchestration/federation/sending-bot-turn.test-fixture'
import { deliverTopicWake } from './topic-wake-delivery'

const session = createOrcaSessionId(() => '22222222-2222-4222-8222-222222222222')

describe('paired Topic mail', () => {
  const rig = usePairedServerRig()
  afterEach(() => {
    vi.restoreAllMocks()
    setStructuredAgentSessionHost(null)
  })

  it('refunds an offline host, replays a lost receipt and wakes the paired bot exactly once', async () => {
    receiveBotHomeMail(rig.server.runtime, botChat('Builder', session))
    const runtime = rig.computer.runtime
    createTopicTables(rig.computer.db.db)
    const topics = new TopicStore(rig.computer.db.db)
    const topicId = topics.createTopic({ title: 'Build', ownerBotId: 'docs' }).id
    const target = { topicId, participantId: 'Builder' }
    topics.addMember({ ...target, participantKind: 'bot', hostId: 'runtime:env_s', wakeable: true })
    const event = topics.postEvent(
      { topicId, kind: 'question', digest: 'Ready?', body: 'Run the build', mentions: ['Builder'] },
      { id: 'docs', kind: 'bot' }
    ).event
    const deliver: TopicWakeDelivery = (member, mail, post) =>
      deliverTopicWake(runtime, post, member, mail)
    const send = rig.transport.call.bind(rig.transport)
    let disconnect = true
    let lost = true
    vi.spyOn(rig.transport, 'call').mockImplementation(async (...args) => {
      if (disconnect) {
        throw Object.assign(new Error('Disconnected'), { code: 'runtime_manually_disconnected' })
      }
      const response = await send(...args)
      if (args[1] === 'orchestration.peerMailDeliver' && response.ok && lost) {
        lost = false
        throw new Error('Lost acknowledgement')
      }
      return response
    })
    const first = await wakeTopicMembers(topics, event, deliver)
    expect(first.wakes).toEqual([
      { participantId: 'Builder', woken: false, reason: 'offline', retryable: true }
    ])
    expect(topics.getTopic(topicId)?.wakesSpent).toBe(0)
    disconnect = false
    expect(await retryTopicWake(topics, target, deliver)).toMatchObject({
      reason: 'unreachable',
      retryable: true
    })
    const mailbox = `karas_session_id:${session}`
    const received = rig.server.db.getAllMessages(mailbox)
    expect(rig.server.db.getUnreadMessages(`karas_session_id:${session}`)).toMatchObject([
      { body: expect.stringContaining('Run the build') }
    ])
    expect(topics.getTopic(topicId)?.wakesSpent).toBe(0)
    const reopened = new TopicStore(rig.computer.db.db)
    expect(await retryTopicWake(reopened, target, deliver)).toEqual({
      participantId: 'Builder',
      woken: true
    })
    expect(rig.server.db.getUnreadMessages(`karas_session_id:${session}`)).toHaveLength(1)
    expect(rig.server.db.getAllMessages(mailbox)).toEqual(received)
    expect(received).toHaveLength(1)
    expect(topics.getTopic(topicId)?.wakesSpent).toBe(1)
    expect(topics.getMember(topicId, target.participantId)?.lastNotifiedSeq).toBe(event.seq)
  })
})
