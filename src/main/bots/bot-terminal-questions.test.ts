import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { AgentStatusIpcPayload } from '../../shared/agent-status/contracts/agent-status-ipc-payload'
import type { AgentTransitionStore } from '../agent-hooks/observations/agent-transition-detector'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { BotHomeCommand } from '../runtime/orchestration/db/bot-home/event-types'
import { testOrcaSessionId } from '../../shared/agent-session/identity/orca-session-address-test-fixture'
import { moveUnreadChatMail } from '../runtime/orchestration/db/bot-home/chat-mail'
import { runBotHomeCommand } from '../runtime/orchestration/db/bot-home/events'
import { notifyAgentQuestionLazy } from '../runtime/orchestration/restored-worker-mail-startup'
import { usePairedServerRig } from '../runtime/rpc/methods/orchestration/federation/paired-server-rig.test-fixture'
import { ORCHESTRATION_CONTRACT_VERSION } from '../../shared/orchestration/orchestration-runtime-capabilities'
import { makeTestBot } from './bot.test-fixture'
import { startBotHomeInbox, botHomeEventAccepted } from './bot-home-inbox'
import { inboxStore } from './bot-home-inbox-store'
import { settleBotHomeTopic } from './bot-home-mail'
import type * as HomeTerminal from './bot-home-terminal'
import { endBotTerminalTurns, watchBotTerminalTurns } from './bot-terminal-turns'

// A real question and answer between two terminals: the orchestration database, the question
// reconciler and the RPC dispatcher are the host's own. Stubbed: which process the Home runs in,
// and the hook rows its agent reports.
const HOME = 'term_home'
const PANE = 'bot-home-1:1'
const ASKER = 'term_asker'
const home = vi.hoisted(() => ({ live: true }))
vi.mock('./bot-home-terminal', async (original) => ({
  ...(await original<typeof HomeTerminal>()),
  findBotTerminalOwner: (_runtime: unknown, handle: string) =>
    home.live && handle === 'term_home'
      ? { botId: 'builder', generation: 1, incarnation: 'process' }
      : null
}))
vi.mock('./bot-home-inbox-store', () => ({
  inboxStore: async (runtime: OrcaRuntimeService, command: BotHomeCommand) =>
    runBotHomeCommand(runtime.getOrchestrationDb().db, command)
}))

const bot = makeTestBot({ id: 'builder', name: 'Builder', surface: 'tui', agent: 'omp' })
const caller = { botId: bot.id, generation: 1, incarnation: 'process', handle: HOME }

describe('a request a terminal Bot reads', () => {
  const rig = usePairedServerRig()
  let runtime: OrcaRuntimeService
  let phase: (state: AgentStatusIpcPayload['state'] | null) => void

  beforeEach(async () => {
    home.live = true
    runtime = rig.server.runtime
    vi.spyOn(runtime.bots, 'list').mockReturnValue([bot])
    // Deliver by hand: no terminal exists for the inbox writer to type into.
    startBotHomeInbox(runtime)()
    const panes: Record<string, string> = { [HOME]: PANE, [ASKER]: 'tab:asker' }
    const pane = (handle: string) =>
      handle === HOME && !home.live ? null : (panes[handle] ?? null)
    vi.spyOn(runtime, 'getTerminalPaneKey').mockImplementation(pane)
    vi.spyOn(runtime, 'getLiveTerminalPaneKey').mockImplementation(pane)
    vi.spyOn(runtime, 'getTerminalHandleForPaneKey').mockImplementation((key) =>
      key === PANE && home.live ? HOME : null
    )
    vi.spyOn(runtime, 'verifyOrchestrationCompatibilityCaller').mockImplementation((evidence) =>
      evidence?.launchToken === 'home-secret'
        ? {
            terminalHandle: HOME,
            paneKey: PANE,
            processIncarnation: 'process',
            launchTokenHash: 'hash',
            hostScope: { kind: 'local', hostId: 'local' }
          }
        : null
    )
    Object.assign(runtime, {
      getOrchestrationMailboxTerminalForHandle: (handle: string) =>
        pane(handle)
          ? {
              ptyId: handle,
              handle,
              paneKeys: [panes[handle]],
              lastAgentStatus: 'idle',
              lastAgentStatusObservedLive: true
            }
          : null,
      isPtyAwaitingUserInput: () => false
    })
    let row: AgentStatusIpcPayload | null = null
    let changed: Parameters<AgentTransitionStore['subscribeStatusRowMutations']>[0] = () => {}
    runtime.agentTransitions.attach({
      getStatusSnapshot: () => (row ? [row] : []),
      getStatusSnapshotForPane: (key) => (row && key === PANE ? [row] : []),
      subscribeStatusRowMutations: (listener) => {
        changed = listener
        return () => {}
      }
    })
    let at = 0
    phase = (state) => {
      const before = row
      at += 1
      row = state && {
        paneKey: PANE,
        worktreeId: 'folder:home',
        state,
        prompt: '',
        agentType: 'omp',
        connectionId: null,
        receivedAt: at,
        stateStartedAt: at
      }
      changed({ before, after: row })
    }
    phase('working')
    await runtime.resumeBotHomes()
    Reflect.get(runtime, 'startQuestionReconciler').call(
      runtime,
      rig.server.db,
      (
        ...args: Parameters<typeof notifyAgentQuestionLazy> extends [unknown, ...infer R]
          ? R
          : never
      ) => notifyAgentQuestionLazy(runtime, ...args)
    )
    const { stop } = watchBotTerminalTurns(runtime, bot.id, { handle: HOME, paneKey: PANE })
    return stop
  })
  afterEach(() => vi.restoreAllMocks())

  const call = (method: string, params: object, launchToken?: string) =>
    rig.server.dispatcher.dispatch({
      id: method,
      authToken: 'local',
      method,
      params,
      orchestrationContractVersion: ORCHESTRATION_CONTRACT_VERSION,
      ...(launchToken
        ? {
            orchestrationCompatibilityEvidence: {
              terminalHandle: HOME,
              paneKey: PANE,
              launchToken
            }
          }
        : {})
    })
  const reply = (id: string, launchToken = 'home-secret') =>
    call('orchestration.reply', { id, body: 'main', from: HOME }, launchToken)

  /** Asks the Bot, then hands the complete mail to its terminal the way the inbox does. */
  async function ask(type: 'question' | 'handoff' = 'question'): Promise<string> {
    const sent = await call('orchestration.send', {
      from: ASKER,
      to: 'bot:Builder',
      type,
      subject: 'Branch',
      body: 'Which branch?'
    })
    expect(sent).toMatchObject({ ok: true })
    const event = await inboxStore(runtime, { kind: 'head', botId: bot.id })
    if (!event) {
      throw new Error('Missing inbox event')
    }
    const claimed = await inboxStore(runtime, { kind: 'claim', caller, id: event.id, attempt: 0 })
    if (!claimed) {
      throw new Error('Missing inbox claim')
    }
    const acceptedAt = await inboxStore(runtime, {
      kind: 'ack',
      caller,
      id: event.id,
      attempt: claimed.attempt
    })
    if (acceptedAt === null) {
      throw new Error('Missing receipt')
    }
    await settleBotHomeTopic(runtime, { ...claimed, acceptedAt })
    await inboxStore(runtime, { kind: 'settle', id: event.id })
    botHomeEventAccepted(runtime, bot.id, event.id)
    return event.messageId
  }
  const settled = async () => {
    await runtime.questionReconciler?.settled()
  }
  const answers = () =>
    rig.server.db.getAllMessages(ASKER).map(({ type, body }) => ({ type, body }))
  const outcome = (id: string) => rig.server.db.getBotRequestOutcome(id)

  it('waits for the whole turn before it tells the asker there was no answer', async () => {
    const id = await ask()
    await settled()
    expect(outcome(id)).toBeNull()
    expect(answers()).toEqual([])
    phase('done')
    await settled()
    expect(outcome(id)).toBe('unanswered')
    expect(answers()).toMatchObject([
      { type: 'status', body: expect.stringContaining('ended its turn without answering') }
    ])
  })

  it.each(['question', 'handoff'] as const)(
    "takes a %s's answer from the Home process alone, once",
    async (type) => {
      const id = await ask(type)
      expect(await reply(id, 'another-terminal')).toMatchObject({
        ok: false,
        error: { code: 'bot_reply_not_yours' }
      })
      expect(answers()).toEqual([])
      expect(await reply(id)).toMatchObject({ ok: true })
      expect(outcome(id)).toBe('answered')
      phase('done')
      await settled()
      expect(answers()).toMatchObject([{ body: 'main' }])
    }
  )

  const workEnded = (id: string) => rig.server.db.getBotRequestOutcomeEnd(id)?.endedAt

  // A handoff that was read stays the reader's job, so its end shows on the sender's card and
  // wakes nobody. A native Chat follows the same rule.
  it('records a handoff its turn left unanswered, and lets a later answer stand', async () => {
    const id = await ask('handoff')
    expect(outcome(id)).toBeNull()
    phase('done')
    await vi.waitFor(() => expect(outcome(id)).toBe('unanswered'))
    phase('working')
    phase('done')
    expect(await reply(id)).toMatchObject({ ok: true })
    expect(outcome(id)).toBe('answered')
    expect(answers()).toMatchObject([{ body: 'main' }])
  })

  it('ends an answered handoff only after the Workers it started and their reports', async () => {
    const { db } = rig.server
    const id = await ask('handoff')
    const runId = db.createRun({
      objective: 'Job',
      coordinatorHandle: HOME,
      coordinatorPaneKey: PANE
    }).id
    const { dispatch } = db.createStartingWorkerDispatch({
      creator: {
        kind: 'terminal',
        starter: 'owner',
        handle: HOME,
        paneKey: PANE,
        processIncarnation: 'process',
        botHome: { botId: bot.id, generation: 1, incarnation: 'process' }
      },
      taskSpec: 'Job',
      taskRunId: runId,
      maxDepth: 3,
      startOptions: {}
    })
    expect(await reply(id)).toMatchObject({ ok: true })
    const turnEnded = (retired = false) =>
      inboxStore(runtime, { kind: 'turnEnded', botId: bot.id, retired })
    expect(await turnEnded()).toEqual([])
    expect(workEnded(id)).toBeNull()
    db.insertMessage({
      runId,
      senderDispatchId: dispatch.id,
      from: `dispatch:${dispatch.id}`,
      to: `run:${runId}`,
      type: 'worker_done',
      subject: 'Done',
      body: 'Built',
      payload: JSON.stringify({
        dispatchId: dispatch.id,
        taskId: dispatch.task_id,
        outcome: 'succeeded'
      })
    })
    db.settleWorkerReport({
      dispatchId: dispatch.id,
      taskId: dispatch.task_id,
      outcome: 'succeeded',
      result: 'Built'
    })
    // The report is not queued yet, but it will wake the Home on this handoff.
    expect(await inboxStore(runtime, { kind: 'coming', botId: bot.id })).toBe(true)
    expect(await turnEnded()).toEqual([])
    expect(workEnded(id)).toBeNull()
    db.db.exec('UPDATE worker_report_receipts SET received_at=1')
    expect(await turnEnded()).toEqual([])
    expect(workEnded(id)).toEqual(expect.any(String))
  })

  it('ends every request it read when the process ends for good', async () => {
    const question = await ask()
    const handoff = await ask('handoff')
    await settled()
    expect([outcome(question), outcome(handoff)]).toEqual([null, null])
    home.live = false
    endBotTerminalTurns(runtime, bot.id, HOME, true)
    await vi.waitFor(() =>
      expect([outcome(question), outcome(handoff)]).toEqual(['unanswered', 'unanswered'])
    )
    expect(answers()).toMatchObject([{ body: expect.stringContaining('your question') }])
  })

  it('holds a question through a host restart until its Home is found or gone', async () => {
    Object.assign(runtime, { botHomesRestored: false })
    const id = await ask()
    home.live = false
    runtime.questionReconciler?.decideAll()
    await settled()
    expect(outcome(id)).toBeNull()
    home.live = true
    await runtime.resumeBotHomes()
    await settled()
    expect(outcome(id)).toBeNull()
    phase('done')
    await settled()
    expect(outcome(id)).toBe('unanswered')
  })

  it('leaves a question open while mail is still on its way to the Home', async () => {
    const id = await ask()
    let coming = true
    Object.assign(runtime, { botHomeMailComing: async () => coming })
    phase('done')
    await settled()
    expect(outcome(id)).toBeNull()
    phase('working')
    coming = false
    phase('done')
    await settled()
    expect(outcome(id)).toBe('unanswered')
  })

  it("answers a Worker's question that moved here with its closed Chat", async () => {
    const { db } = rig.server
    const runId = db.createRun({
      objective: 'Job',
      coordinatorHandle: null,
      coordinatorPaneKey: null,
      coordinatorOrcaSessionId: testOrcaSessionId('00000000-0000-4000-8000-00000000c4a7')
    }).id
    const { dispatch } = db.createStartingWorkerDispatch({
      creator: {
        kind: 'terminal',
        starter: 'owner',
        handle: 'term_starter',
        paneKey: 'tab:starter',
        processIncarnation: 'starter'
      },
      taskSpec: 'Job',
      taskRunId: runId,
      maxDepth: 3,
      startOptions: {}
    })
    const { question } = db.createQuestion({
      runId,
      dispatchId: dispatch.id,
      askerHandle: 'term_worker',
      question: 'Which branch?'
    })
    const id = question.message_id
    const generation = db.getRun(runId)?.consumer_generation
    expect(await reply(id)).toMatchObject({ ok: false })
    moveUnreadChatMail(db, bot.id, [{ id, images: [] }])
    expect(await reply(id, 'another-terminal')).toMatchObject({ ok: false })
    expect(await reply(id)).toMatchObject({ ok: true })
    expect(db.getQuestion(id)).toMatchObject({ status: 'answered', answer_body: 'main' })
    // The Run stays the closed Chat's, so its Workers' reports still follow the Bot.
    expect(db.getRun(runId)?.consumer_generation).toBe(generation)
  })

  it('refuses the answer of a process the Bot no longer owns', async () => {
    const id = await ask()
    home.live = false
    expect(await reply(id)).toMatchObject({ ok: false, error: { code: 'bot_reply_not_yours' } })
    expect(outcome(id)).not.toBe('answered')
  })

  it('says the Bot waits on its owner instead of ending the question', async () => {
    const id = await ask()
    phase('waiting')
    await settled()
    expect(outcome(id)).toBeNull()
    expect(answers()).toMatchObject([{ body: expect.stringContaining('owner') }])
    phase('working')
    expect(await reply(id)).toMatchObject({ ok: true })
    phase('done')
    await settled()
    expect(outcome(id)).toBe('answered')
    expect(answers()).toHaveLength(2)
  })
})
