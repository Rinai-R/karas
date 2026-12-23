import { beforeEach, afterEach, describe, expect, it, vi } from 'vitest'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { BotHomeCommand } from '../runtime/orchestration/db/bot-home/event-types'
import { runBotHomeCommand } from '../runtime/orchestration/db/bot-home/events'
import { usePairedServerRig } from '../runtime/rpc/methods/orchestration/federation/paired-server-rig.test-fixture'
import { makeTestBot } from './bot.test-fixture'
import { runtimeBotAutomationSessions } from './bot-automation-sessions'
import { runGate, watchBackgroundRun } from './bot-background-run'
import { prepareBotChat } from './bot-chat-preparation'
import { changeBotHome } from './bot-home-guard'
import { startBotHomeInbox } from './bot-home-inbox'
import { BotLookAroundRunner } from './bot-look-around-runner'
import { BotLookAroundStore } from './bot-look-around-store'
import { startTidyUpTurn } from './bot-memory-tidy-up-reply'
import { beginTidyUp, tidyUpState } from './bot-memory-tidy-up'
import type * as BotHome from './bot-home'
import type * as OwnSkills from './bot-own-skills'

const started = vi.hoisted(() => vi.fn())
vi.mock('../runtime/rpc/methods/structured-agent-session-create-background', () => ({
  createBackgroundStructuredAgentSession: started
}))
vi.mock('./bot-chat-launch-options', () => ({ botChatLaunchOptions: () => ({}) }))
vi.mock('./bot-home', async (original) => ({
  ...(await original<typeof BotHome>()),
  botHomeFolder: () => '/bots/scout'
}))
vi.mock('./bot-own-skills', async (original) => ({
  ...(await original<typeof OwnSkills>()),
  linkBotOwnSkills: vi.fn(async () => {})
}))
vi.mock('./bot-home-inbox-store', () => ({
  inboxStore: async (runtime: OrcaRuntimeService, command: BotHomeCommand) =>
    runBotHomeCommand(runtime.getOrchestrationDb().db, command)
}))

const bot = makeTestBot({
  id: 'scout',
  name: 'Scout',
  surface: 'tui',
  agent: 'claude',
  permissionMode: 'full-access'
})
const NOW = Date.UTC(2026, 11, 23)
const power = {
  settled: () => true,
  checkFullWake: async () => true,
  suspends: () => 0,
  epoch: () => 0,
  awakeNow: () => NOW,
  wallNow: () => NOW,
  holdAwake: () => () => {}
}

// The read-only limits of a look and a tidy-up are keyed to the session the host recorded for the
// run, so the prompt must reach that session and never the terminal, which has the Bot's own rights.
describe('a read-only run of a terminal Bot', () => {
  const rig = usePairedServerRig()
  let runtime: OrcaRuntimeService
  let store: BotLookAroundStore

  beforeEach(() => {
    started.mockReset().mockResolvedValue({ ok: true })
    runtime = rig.server.runtime
    vi.spyOn(runtime.bots, 'list').mockReturnValue([bot])
    startBotHomeInbox(runtime)()
    store = new BotLookAroundStore({ read: () => null, write: async () => {} }, () => {})
    Object.assign(runtime, { lookAround: store })
  })
  afterEach(() => vi.restoreAllMocks())

  const queued = () => rig.server.db.db.prepare('SELECT source FROM bot_home_events').all()
  const session = () => String(started.mock.calls[0]?.[0].envelope.sessionId)
  const recordTidyUp = (id: string) =>
    store.update(bot.id, (state) => ({
      state: { ...state, tidyUp: beginTidyUp(tidyUpState(state), id, 1) },
      result: null
    }))

  it('looks around in its own recorded session', async () => {
    store.update(bot.id, (state) => ({ state: { ...state, armedAt: 1 }, result: null }))
    const runner = new BotLookAroundRunner({
      bots: () => [bot],
      store,
      hadConversation: async () => true,
      sessions: runtimeBotAutomationSessions(runtime),
      watchTurns: async () => ({
        next: async () => ({ outcome: 'success', message: 'Nothing new' }),
        dispose() {}
      }),
      stopTurn: async () => ({ outcome: 'accepted' }),
      turnRunning: () => false,
      usageLimitOf: async () => null,
      usageLimitContinues: async () => false,
      closeSupersededLooks: async () => {},
      turnOff: async () => {},
      power,
      now: () => NOW
    })
    expect(runner.lookNow(bot.id)).toEqual({ started: true })
    await vi.waitFor(() => expect(store.get(bot.id).runs[0]?.endedAt).toBeTypeOf('number'))
    expect(store.get(bot.id).runs[0]).toMatchObject({ sessionId: session() })
    expect(store.get(bot.id).runs[0].error).toBeUndefined()
    expect(store.botOfLook(session())).toBe(bot.id)
    expect(queued()).toEqual([])
  })

  it('tidies its memory in its own recorded session', async () => {
    recordTidyUp('tidy-up')
    const watch = watchBackgroundRun(power, 'tidy-up')
    const run = startTidyUpTurn(
      watch,
      {
        watchTurns: async () => ({ next: async () => ({ unavailable: 'unread' }), dispose() {} }),
        sessions: runtimeBotAutomationSessions(runtime),
        stopTurn: async () => ({ outcome: 'accepted' })
      },
      runGate(power, { scheduled: false, mayStart: () => true }),
      bot,
      'tidy-up',
      'Tidy the memory below.'
    )
    await vi.waitFor(() => expect(started).toHaveBeenCalledTimes(1))
    run.dispose()
    watch.end()
    expect(session()).toBe('tidy-up')
    expect(store.botOfTidyUp(session())).toBe(bot.id)
    expect(queued()).toEqual([])
  })

  it('refuses a run the host has no record of, and every run during a switch', async () => {
    await expect(
      runtimeBotAutomationSessions(runtime).startConversation(bot, {
        title: 'Look around',
        text: 'Read',
        actsFor: { actsFor: [{ kind: 'owner' }] },
        sessionId: 'unrecorded'
      })
    ).rejects.toThrow('surface_requires_terminal')
    const prepare = (sessionId: string) => prepareBotChat(bot, { sessionId }, { lookAround: store })
    await expect(prepare('unrecorded')).rejects.toThrow('surface_requires_terminal')
    recordTidyUp('recorded')
    await expect(prepare('recorded')).resolves.toBeUndefined()
    await changeBotHome(bot.id, async () => {
      await expect(prepare('recorded')).rejects.toThrow('switching')
    })
    expect(started).not.toHaveBeenCalled()
    expect(queued()).toEqual([])
  })
})
