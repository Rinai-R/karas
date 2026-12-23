import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Bot } from '../../shared/bot-types'
import { testOrcaSessionId } from '../../shared/agent-session/identity/orca-session-address-test-fixture'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { BotHomeCommand } from '../runtime/orchestration/db/bot-home/event-types'
import { runBotHomeCommand } from '../runtime/orchestration/db/bot-home/events'
import type * as Lineage from '../runtime/orchestration/addressing/session-lineage/structured-session-lineage'
import { usePairedServerRig } from '../runtime/rpc/methods/orchestration/federation/paired-server-rig.test-fixture'
import { makeTestBot } from './bot.test-fixture'
import { takeOverChatMail } from './bot-chat-mail'
import { startBotHomeInbox } from './bot-home-inbox'
import { inboxStore } from './bot-home-inbox-store'
import { botHomeMailbox, isBotHomeMailCurrent, settleBotHomeTopic } from './bot-home-mail'
import { replaceBotHome } from './bot-home-surface'
import type { BotRequestAsker } from '../../shared/bots/bot-acts-for'
import type { BotRequestPurpose } from './bot-request-policy'

// The orchestration database, the inbox and the sender notices are the host's own. Stubbed: the
// session records, closing a chat, and what a chat's journal says became of a card it was handed.
const HOME = testOrcaSessionId('00000000-0000-4000-8000-00000000c4a7')
const SIDE = testOrcaSessionId('00000000-0000-4000-8000-00000000c4a8')
const TEAMMATE = testOrcaSessionId('00000000-0000-4000-8000-00000000c4a9')
const address = (id: string) => `karas_session_id:${id}`
const ASKER = 'term_asker'

const chats = vi.hoisted(() => {
  const records: { sessionId: string }[] = []
  return { close: vi.fn(), observe: vi.fn(), records }
})
vi.mock('./bot-chat-replacement', () => ({ closeReplacedBotChat: chats.close }))
vi.mock('./bot-chat-session', () => ({
  runtimeBotChats: vi.fn(),
  requireStructuredHost: async () => ({
    mailObservation: chats.observe,
    deps: { store: { conversationsKeyedBy: () => chats.records } }
  })
}))
vi.mock(
  '../runtime/orchestration/addressing/session-lineage/structured-session-lineage',
  async (original) => ({
    ...(await original<typeof Lineage>()),
    readAgentSessionRecordStore: () => null
  })
)
vi.mock('../runtime/orchestration/mailbox/structured-mail/bot-item-mail-images', () => ({
  botItemMailImageBlocks: ({ payload }: { payload: string | null }) =>
    (JSON.parse(payload ?? '{}').images ?? []).map((path: string) => ({ type: 'image-ref', path }))
}))
vi.mock('./bot-home-inbox-store', () => ({
  inboxStore: async (runtime: OrcaRuntimeService, command: BotHomeCommand) =>
    runBotHomeCommand(runtime.getOrchestrationDb().db, command)
}))

const chatBot = makeTestBot({ id: 'atlas', name: 'Atlas', agent: 'omp', chatSessionId: HOME })
const tuiBot: Bot = { ...chatBot, surface: 'tui', generation: 1 }
const owner: BotRequestAsker = { kind: 'owner' }
const teammate: BotRequestAsker = {
  kind: 'person',
  source: 'karas',
  userId: 'mia',
  name: 'Mia',
  workspaceId: null,
  role: 'member'
}

describe("a Chat's unread mail when its Bot moves to a terminal", () => {
  const rig = usePairedServerRig()
  let runtime: OrcaRuntimeService
  let current: Bot

  beforeEach(() => {
    runtime = rig.server.runtime
    current = chatBot
    chats.records = [HOME, SIDE, TEAMMATE].map((sessionId) => ({ sessionId }))
    chats.close.mockReset().mockResolvedValue({ stopped: true })
    chats.observe.mockReset().mockResolvedValue({
      epoch: '',
      state: { kind: 'waiting' },
      body: null,
      withdrawal: 'unknown'
    })
    vi.spyOn(runtime.bots, 'list').mockImplementation(() => [current])
    vi.spyOn(runtime, 'getLiveTerminalPaneKey').mockImplementation((handle) =>
      handle === ASKER ? 'tab:asker' : null
    )
    startBotHomeInbox(runtime)()
    rig.server.db.recordBotConversationActsFor(TEAMMATE, { actsFor: [teammate] })
  })
  afterEach(() => vi.restoreAllMocks())

  const db = () => rig.server.db
  function request(
    id: string,
    type: BotRequestPurpose,
    options: { to?: string; askers?: BotRequestAsker[]; from?: string; images?: string[] } = {}
  ) {
    const { to = address(HOME), askers = [owner], from = ASKER, images = [] } = options
    const admitted = db().admitBotRequest({
      rootKey: id,
      fromBotId: null,
      toBotId: chatBot.id,
      purpose: type,
      depth: 1,
      record: JSON.stringify({
        fromBotId: null,
        fromBotName: null,
        toBotId: chatBot.id,
        toBotName: chatBot.name,
        purpose: type,
        depth: 1,
        askers,
        request: null,
        conversation: null
      }),
      message: {
        id,
        from,
        to,
        subject: id,
        body: `Body of ${id}`,
        type,
        payload: JSON.stringify({ images })
      }
    })
    expect(admitted.kind).toBe('sent')
    return id
  }
  const events = () =>
    db()
      .db.prepare('SELECT source, message_id AS id, state FROM bot_home_events ORDER BY seq')
      .all()
      .map((row) => ({ ...row }))
  const notices = () =>
    db()
      .getAllMessages(ASKER)
      .map(({ body }) => body)
  const toTerminal = () =>
    replaceBotHome(runtime, chatBot, async () => {
      current = tuiBot
      return current
    })
  /** The terminal reads the whole event and acknowledges it, as the inbox CLI does. */
  async function receive(id: string) {
    const caller = { botId: chatBot.id, generation: 1, incarnation: 'process', handle: 'term_home' }
    const head = await inboxStore(runtime, { kind: 'head', botId: chatBot.id })
    expect(head).toMatchObject({ messageId: id })
    if (!head || !isBotHomeMailCurrent(runtime, head)) {
      throw new Error('The inbox would cancel this mail')
    }
    const event = await inboxStore(runtime, { kind: 'claim', caller, id: head.id, attempt: 0 })
    const attempt = event?.attempt ?? 0
    const acceptedAt = await inboxStore(runtime, { kind: 'ack', caller, id: head.id, attempt })
    if (!event || acceptedAt === null) {
      throw new Error('Missing receipt')
    }
    await settleBotHomeTopic(runtime, { ...event, acceptedAt })
    await inboxStore(runtime, { kind: 'settle', id: head.id })
    return event.body
  }

  it('moves a mention, a question and a handoff once each, oldest first', async () => {
    request('mention', 'status', { from: 'topic:auth' })
    request('question', 'question', { images: ['/store/shot.png'] })
    request('handoff', 'handoff', { to: address(SIDE) })
    await toTerminal()
    const moved = [
      { source: 'topic', id: 'mention', state: 'pending' },
      { source: 'mail', id: 'question', state: 'pending' },
      { source: 'mail', id: 'handoff', state: 'pending' }
    ]
    expect(events()).toEqual(moved)
    expect(notices()).toEqual([])
    // A start after another change runs it again and finds nothing left to move.
    await takeOverChatMail(runtime, { ...tuiBot, generation: 2 })
    expect(events()).toEqual(moved)
    expect(await receive('mention')).toContain('Body of mention')
    expect(await receive('question')).toContain('/store/shot.png')
    expect(await receive('handoff')).toContain('Body of handoff')
    expect(await inboxStore(runtime, { kind: 'count', botId: chatBot.id })).toBe(0)
    expect(db().getMessageById('question')).toMatchObject({
      read: 1,
      to_handle: botHomeMailbox(chatBot.id)
    })
  })

  it('moves an answer and mail kept for a Run its Chat coordinates, but no Worker report', async () => {
    const run = db().createRun({
      objective: 'Job',
      coordinatorHandle: null,
      coordinatorPaneKey: null,
      coordinatorOrcaSessionId: HOME
    }).id
    db().insertMessage({
      id: 'answer',
      from: ASKER,
      to: address(HOME),
      subject: 'Re',
      body: 'main'
    })
    db().insertMessage({ id: 'run-mail', from: ASKER, to: `run:${run}`, runId: run, subject: 'Hi' })
    db().insertMessage({
      id: 'private',
      from: ASKER,
      to: address(TEAMMATE),
      subject: 'Re',
      body: "Mia's"
    })
    await toTerminal()
    expect(events().map(({ id }) => id)).toEqual(['answer', 'run-mail'])
    expect(db().getMessageById('private')).toMatchObject({ read: 0, to_handle: address(TEAMMATE) })
  })

  it('returns what another person asked for to its sender, by the rule of a new Chat', async () => {
    request('theirs', 'question', { askers: [teammate] })
    request('their-chat', 'handoff', { to: address(TEAMMATE) })
    request('ours', 'question')
    await toTerminal()
    await runtime.questionReconciler?.settled()
    expect(events().map(({ id }) => id)).toEqual(['ours'])
    expect(db().getBotRequestOutcome('their-chat')).toBe('dropped')
    expect(db().getMessageById('theirs')).toMatchObject({ read: 1 })
    expect(notices()).toContainEqual(
      expect.stringContaining('Atlas moved to a terminal before it read your handoff')
    )
    expect(db().getBotRequestOutcome('ours')).toBeNull()
  })

  it('leaves mail its Chat already took, and moves a card still waiting there', async () => {
    const card = (id: string, operation: string) =>
      db().reserveStructuredMailSend({
        mailbox_handle: address(HOME),
        message_id: request(id, 'question'),
        session_id: HOME,
        operation_id: operation,
        minted_at_ms: 1
      })
    expect([card('taken', 'op-taken'), card('waiting', 'op-waiting')]).toEqual([true, true])
    const stale = vi.spyOn(runtime, 'withdrawStaleChatMail').mockImplementation(() => {})
    const message = db().getMessageById('taken')
    const subject = 'taken'
    const body = 'Body of taken'
    const payload = message?.payload ?? ''
    const text = `${subject}${body}${payload}`
    chats.observe.mockImplementation(async (row: { operation_id: string }) =>
      row.operation_id === 'op-waiting'
        ? { epoch: '', state: { kind: 'waiting' }, body: null, withdrawal: 'unknown' }
        : {
            epoch: '',
            state: { kind: 'accepted' },
            withdrawal: 'unknown',
            body: {
              kind: 'message',
              role: 'user',
              blocks: [{ type: 'text', text }],
              from: {
                kind: 'agent',
                senders: [],
                orchestration: {
                  message: 'mail-notice',
                  mailbox: address(HOME),
                  dispatchId: null,
                  messages: [
                    {
                      messageId: 'taken',
                      runId: message?.run_id,
                      from: ASKER,
                      content: {
                        subject: [0, subject.length],
                        body: [subject.length, subject.length + body.length],
                        payload: [subject.length + body.length, text.length]
                      }
                    }
                  ]
                }
              }
            }
          }
    )
    await toTerminal()
    expect(events().map(({ id }) => id)).toEqual(['waiting'])
    expect(db().getMessageById('taken')).toMatchObject({ read: 1, to_handle: address(HOME) })
    expect(stale).toHaveBeenCalledWith(new Set([address(HOME)]))
    // The old card names a mailbox this mail has left, so that chat can never be handed it again.
    expect(db().areUnreadMessages(address(HOME), ['waiting'])).toBe(false)
  })

  it('keeps the mail of a Chat it closed when the switch then fails', async () => {
    request('home-mail', 'question')
    request('side-mail', 'question', { to: address(SIDE) })
    request('theirs', 'handoff', { askers: [teammate] })
    chats.close.mockImplementation(async (_runtime: unknown, id: string) =>
      id === SIDE ? { stopped: false, reason: 'still running' } : { stopped: true }
    )
    await expect(toTerminal()).rejects.toThrow('still running')
    expect(current).toBe(chatBot)
    // Home closed, so its mail waits in the inbox, which wakes the Chat again. The rest is untouched.
    expect(events().map(({ id }) => id)).toEqual(['home-mail'])
    expect(db().getMessageById('side-mail')).toMatchObject({ read: 0, to_handle: address(SIDE) })
    expect(db().getBotRequestOutcome('theirs')).toBeNull()
    chats.close.mockResolvedValue({ stopped: true })
    await expect(
      replaceBotHome(runtime, chatBot, async () => {
        throw new Error('disk full')
      })
    ).rejects.toThrow('disk full')
    expect(events().map(({ id }) => id)).toEqual(['home-mail', 'side-mail'])
    await toTerminal()
    expect(events().map(({ id }) => id)).toEqual(['home-mail', 'side-mail'])
    expect(db().getBotRequestOutcome('theirs')).toBe('dropped')
  })

  it('moves everything or nothing, and finishes on the next open', async () => {
    request('first', 'question')
    request('second', 'question')
    db().db.exec(`CREATE TRIGGER full BEFORE INSERT ON bot_home_events WHEN NEW.message_id='second'
      BEGIN SELECT RAISE(ABORT, 'disk full'); END`)
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    // The switch itself is saved, so the move must not report it as failed.
    await expect(toTerminal()).resolves.toMatchObject({ surface: 'tui' })
    expect(warn).toHaveBeenCalled()
    expect(events()).toEqual([])
    expect(db().areUnreadMessages(address(HOME), ['first', 'second'])).toBe(true)
    expect(notices()).toEqual([])
    db().db.exec('DROP TRIGGER full')
    await takeOverChatMail(runtime, tuiBot)
    expect(events().map(({ id }) => id)).toEqual(['first', 'second'])
  })
})
