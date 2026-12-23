import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { TopicEventRecord } from '../../shared/topics/topic-schema'
import { PluginTriggerHost, TriggerInboxWriteError } from '../plugins/triggers/plugin-trigger-host'
import { deliverTriggerItem } from '../runtime/construction/runtime-plugin-trigger-service'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { BotHomeCommand } from '../runtime/orchestration/db/bot-home/event-types'
import { runBotHomeCommand } from '../runtime/orchestration/db/bot-home/events'
import { sendBotSetupHome } from '../runtime/rpc/methods/bots-setup-home'
import { usePairedServerRig } from '../runtime/rpc/methods/orchestration/federation/paired-server-rig.test-fixture'
import { memoryBotItemsRemote } from '../runtime/rpc/methods/orchestration/messaging/bot-recipient.test-fixture'
import { deliverTopicWake } from '../runtime/rpc/methods/topics/topic-wake-delivery'
import { makeTestBot } from './bot.test-fixture'
import { runtimeBotAutomationSessions } from './bot-automation-sessions'
import { botHomeRunTurn, finishBotAutomation } from './bot-home-automation'
import { getBotHomeAcceptance, startBotHomeInbox } from './bot-home-inbox'
import { inboxStore } from './bot-home-inbox-store'
import { botHomeMailbox, settleBotHomeTopic } from './bot-home-mail'
import { BotItemsStore } from './bot-items-store'

// Use the real inbox transaction on the test database without spawning the orchestration worker.
vi.mock('./bot-home-inbox-store', () => ({
  inboxStore: async (runtime: OrcaRuntimeService, command: BotHomeCommand) =>
    runBotHomeCommand(runtime.getOrchestrationDb().db, command)
}))

const bot = makeTestBot({ id: 'builder', name: 'Builder', surface: 'tui', agent: 'claude' })
const botId = bot.id
const caller = { botId, generation: 1, incarnation: 'process', handle: 'term_home' }
const event: TopicEventRecord = {
  topicId: 'topic_1',
  id: 'tev_1',
  seq: 1,
  kind: 'note',
  authorKind: 'human',
  authorId: 'human:owner',
  digest: 'Build',
  body: 'Check the build',
  mentions: [botId],
  artifacts: [],
  createdAt: '2026-12-17T00:00:00.000Z'
}
const member = {
  topicId: event.topicId,
  participantKind: 'bot' as const,
  participantId: botId,
  hostId: 'local',
  wakeable: true,
  lastReadSeq: 0,
  lastNotifiedSeq: 0,
  announcedSeq: 0,
  joinedAt: event.createdAt
}
const mail = { subject: 'Mention', body: 'Check the build' }

async function acceptHead(runtime: OrcaRuntimeService) {
  const head = await inboxStore(runtime, { kind: 'head', botId })
  if (!head) {
    throw new Error('Missing inbox event')
  }
  const { id, attempt, operationId } = head
  const claimed = await inboxStore(runtime, { kind: 'claim', caller, id, attempt })
  if (!claimed) {
    throw new Error('Missing inbox claim')
  }
  await inboxStore(runtime, { kind: 'ack', caller, id, attempt: claimed.attempt })
  const accepted = await getBotHomeAcceptance(runtime, botId, operationId)
  if (!accepted) {
    throw new Error('Missing inbox receipt')
  }
  return accepted
}

describe('Bot terminal Home wake sources', () => {
  const rig = usePairedServerRig()
  let runtime: OrcaRuntimeService
  beforeEach(() => {
    runtime = rig.server.runtime
    vi.spyOn(runtime.bots, 'list').mockReturnValue([bot])
    // Keep the host offline while inspecting and consuming the durable queue directly.
    startBotHomeInbox(runtime)()
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('replays the leased trigger batch after an Item commit and an inbox failure', async () => {
    const items = BotItemsStore.open(':memory:')
    vi.spyOn(runtime.botItems, 'store').mockReturnValue(memoryBotItemsRemote(items))
    vi.spyOn(runtime.botItems, 'changed').mockImplementation(() => {})
    let now = 1000
    const engine = {
      isRunning: () => true,
      checkpoint: () => ({
        config: { enabled: true, botId },
        binding: 'bound',
        cursor: null,
        health: 'ready',
        start: 0,
        next: null,
        rounds: 0
      })
    }
    const host = new PluginTriggerHost({
      now: () => now,
      onDispatch: (_, batch) => deliverTriggerItem(runtime, engine, batch)
    })
    try {
      rig.server.db.db.exec(`CREATE TRIGGER fail_event BEFORE INSERT ON bot_home_events
        BEGIN SELECT RAISE(ABORT, 'offline'); END`)
      await expect(
        host.ingestEvent(
          {
            source: 'build',
            convKey: 'job',
            dedupeKey: 'job:1',
            trusted: true,
            eventType: 'finished',
            payload: { result: 'complete' }
          },
          { target: botId, binding: 'bound' }
        )
      ).rejects.toBeInstanceOf(TriggerInboxWriteError)
      const item = items.byNumber(1)
      expect(item).toMatchObject({ status: 'planned', chatId: 'bot-home:builder' })
      rig.server.db.db.exec('DROP TRIGGER fail_event')
      now += 60_001
      await host.flush()
      const accepted = await acceptHead(runtime)
      expect(accepted).toMatchObject({
        source: 'trigger',
        sourceKey: item?.uid,
        messageId: item?.uid
      })
      expect(accepted.body).toContain('complete')
      expect(items.byNumber(1)).toEqual(item)
      expect(items.newestNumber()).toBe(1)
    } finally {
      host.close()
      items.dispose()
    }
  })

  it.each(['local', 'runtime:env_s'])(
    'replays a Topic mention once on %s and advances mail only on ack',
    async (hostId) => {
      const sender = hostId === 'local' ? runtime : rig.computer.runtime
      const deliver = () => deliverTopicWake(sender, event, { ...member, hostId }, mail)
      expect(await deliver()).toBe(true)
      expect(await deliver()).toBe(true)
      const mailbox = botHomeMailbox(botId)
      const unread = rig.server.db.getUnreadMessages(mailbox)
      expect(unread).toMatchObject([{ subject: mail.subject, body: mail.body }])
      const accepted = await acceptHead(runtime)
      expect(accepted).toMatchObject({ source: 'topic', messageId: unread[0]!.id })
      await expect(settleBotHomeTopic(runtime, { ...accepted, botId: 'other' })).rejects.toThrow()
      expect(rig.server.db.getUnreadMessages(mailbox)).toEqual(unread)
      await settleBotHomeTopic(runtime, accepted)
      await settleBotHomeTopic(runtime, accepted)
      expect(rig.server.db.getUnreadMessages(mailbox)).toEqual([])
      expect(rig.server.db.getAllMessages(mailbox)).toMatchObject([
        { id: accepted.messageId, read: 1, delivered_at: expect.any(String) }
      ])
    }
  )

  it('rolls back a Topic message when it cannot commit its event', async () => {
    rig.server.db.db.exec(`CREATE TRIGGER fail_event BEFORE INSERT ON bot_home_events
      BEGIN SELECT RAISE(ABORT, 'unavailable'); END`)
    await expect(deliverTopicWake(runtime, event, member, mail)).rejects.toThrow('unavailable')
    expect(rig.server.db.getAllMessages(botHomeMailbox(botId))).toEqual([])
    rig.server.db.db.exec('DROP TRIGGER fail_event')
    expect(await deliverTopicWake(runtime, event, member, mail)).toBe(true)
    expect((await acceptHead(runtime)).body).toContain(mail.body)
  })

  it('retains one immutable setup message per offer across replays', async () => {
    await sendBotSetupHome(runtime, bot, 'First instructions', 'offer-1')
    await sendBotSetupHome(runtime, bot, 'Changed instructions', 'offer-1')
    expect(await acceptHead(runtime)).toMatchObject({ source: 'setup', body: 'First instructions' })
    await sendBotSetupHome(runtime, bot, 'First instructions', 'offer-1')
    expect(await inboxStore(runtime, { kind: 'count', botId })).toBe(0)
  })

  it('withdraws a run at its first-message gate and isolates private and group prompts', async () => {
    const sessions = runtimeBotAutomationSessions(runtime)
    let wanted = true
    await expect(
      sessions.startConversation(bot, {
        title: 'Check',
        text: 'Check',
        actsFor: { actsFor: [{ kind: 'owner' }] },
        beforeFirstMessage: () => {
          wanted = false
        },
        beforeDelivery: () => wanted
      })
    ).rejects.toMatchObject({ name: 'AbortError' })
    await expect(sessions.sendToChat(bot, { accountId: 'other' }, 'Private')).rejects.toThrow()
    await expect(sessions.sendToBotChat(bot, 'bot-group-member-1', 'Group')).rejects.toThrow()
    await expect(sessions.sendToSession(bot, 'private', 'Private')).rejects.toThrow()
    expect(await inboxStore(runtime, { kind: 'count', botId })).toBe(0)
  })

  it('cancels an already queued run when the launch is withdrawn', async () => {
    const controller = new AbortController()
    const queued = Promise.withResolvers<void>()
    const pending = runtimeBotAutomationSessions(runtime).sendToChat(bot, 'owner', 'Check', {
      runId: 'run-1',
      messageId: 'message-1',
      signal: controller.signal,
      beforeDelivery: () => {
        queued.resolve()
        return true
      }
    })
    await queued.promise
    expect(await inboxStore(runtime, { kind: 'count', botId })).toBe(1)
    controller.abort()
    await expect(pending).rejects.toMatchObject({ name: 'AbortError' })
    expect(await inboxStore(runtime, { kind: 'count', botId })).toBe(0)
  })

  it('keeps acceptance separate from the explicit result and rejects changed replies', async () => {
    const sessions = runtimeBotAutomationSessions(runtime)
    const started = Promise.withResolvers<void>()
    const pending = sessions.sendToChat(bot, 'owner', 'Report the build', {
      runId: 'run-1',
      messageId: 'message-1',
      beforeDelivery: () => {
        started.resolve()
        return true
      }
    })
    await started.promise
    const accepted = await acceptHead(runtime)
    expect(accepted.sourceKey).toBe(JSON.stringify(['run-1', 'message-1']))
    const observer = new AbortController()
    const withoutReply = botHomeRunTurn(runtime, accepted.id, observer.signal)
    observer.abort()
    expect(await withoutReply).toEqual({ unavailable: 'unread' })
    await finishBotAutomation(runtime, accepted, 'Built')
    await finishBotAutomation(runtime, accepted, 'Built')
    await expect(finishBotAutomation(runtime, accepted, 'Different')).rejects.toThrow()
    const send = await pending
    expect(await send.terminal?.turn).toEqual({ outcome: 'success', message: 'Built' })
  })
})
