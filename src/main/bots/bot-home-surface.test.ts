import { beforeEach, expect, it, vi } from 'vitest'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { makeTestBot } from './bot.test-fixture'
import { admitBotHome, assertBotChatWritable, changeBotHome } from './bot-home-guard'
import { ensureBotHome, replaceBotHome } from './bot-home-surface'

const terminal = vi.hoisted(() => ({ openBotTerminal: vi.fn(), closeBotTerminal: vi.fn() }))
const chats = vi.hoisted(() => ({ close: vi.fn(), records: vi.fn() }))
vi.mock('./bot-home-terminal', () => terminal)
const noteHome = vi.hoisted(() => vi.fn())
vi.mock('./bot-home-inbox-state', () => ({ noteBotHome: noteHome }))
vi.mock('./bot-chat-mail', () => ({
  moveChatMail: vi.fn(async () => {}),
  takeOverChatMail: vi.fn(async () => {})
}))
vi.mock('./bot-chat-replacement', () => ({ closeReplacedBotChat: chats.close }))
vi.mock('./bot-chat-session', () => ({
  requireStructuredHost: async () => ({ deps: { store: { conversationsKeyedBy: chats.records } } })
}))

const bot = makeTestBot({ id: 'atlas', surface: 'tui', agent: 'omp', generation: 4 })
// oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the fixture provides the bot lookup and mocks both surface adapters.
const runtime = {
  bots: { list: () => [bot], assertEnabled: () => undefined }
} as unknown as OrcaRuntimeService
const target = { surface: 'tui', handle: 't1', generation: 4, paneKey: 'p1' }

beforeEach(() => vi.resetAllMocks())

it('joins simultaneous phone, desktop and delivery opens, then resolves a new live binding', async () => {
  terminal.openBotTerminal
    .mockResolvedValueOnce(target)
    .mockResolvedValueOnce({ ...target, handle: 't2' })
  const opens = await Promise.all([1, 2, 3].map(() => ensureBotHome(runtime, bot.id)))
  expect(opens).toEqual([target, target, target])
  expect(terminal.openBotTerminal).toHaveBeenCalledTimes(1)
  // A Worker's Run names this pane, so the Bot's next Home can still claim its reports.
  expect(noteHome).toHaveBeenCalledWith(runtime, bot.id, 'p1')
  expect(await ensureBotHome(runtime, bot.id)).toMatchObject({ handle: 't2' })
})

it('releases a failed start without falling back to a structured session', async () => {
  terminal.openBotTerminal.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(target)
  const chat = vi.fn()
  await expect(ensureBotHome(runtime, bot.id, chat)).rejects.toThrow('offline')
  expect(await ensureBotHome(runtime, bot.id, chat)).toEqual(target)
  expect(chat).not.toHaveBeenCalled()
  expect(() => assertBotChatWritable(bot)).toThrow('surface_requires_terminal')
})

it('drains admitted writes, blocks late arrivals and releases the fence on a refused close', async () => {
  const writes: string[] = []
  const { promise, resolve: finish } = Promise.withResolvers<void>()
  const admitted = admitBotHome(bot.id, async () => {
    await promise
    writes.push('finished')
  })
  await Promise.resolve()
  terminal.closeBotTerminal.mockRejectedValueOnce(new Error('still running'))
  const switched = changeBotHome(bot.id, async () => {
    writes.push('closing')
    await replaceBotHome(runtime, bot, async () => {
      writes.push('saved')
      return bot
    })
  })
  await expect(ensureBotHome(runtime, bot.id)).rejects.toThrow('switching')
  expect(writes).toEqual([])
  finish()
  await admitted
  await expect(switched).rejects.toThrow('still running')
  expect(writes).toEqual(['finished', 'closing'])
  terminal.openBotTerminal.mockResolvedValueOnce(target)
  expect(await ensureBotHome(runtime, bot.id)).toEqual(target)
})

it('requires exit proof from side chats as well as the original Home', async () => {
  chats.records.mockReturnValue([{ sessionId: 'home' }, { sessionId: 'side' }])
  chats.close
    .mockResolvedValueOnce({ stopped: true })
    .mockResolvedValueOnce({ stopped: false, reason: 'pending start' })
  const save = vi.fn()
  await expect(replaceBotHome(runtime, { ...bot, surface: 'chat' }, save)).rejects.toThrow(
    'pending start'
  )
  expect(save).not.toHaveBeenCalled()
  expect(chats.close.mock.calls.map(([, id]) => id)).toEqual(['home', 'side'])
})

it('opens a legacy chat without spawning a terminal', async () => {
  const legacy = { ...bot, surface: undefined, generation: undefined }
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the supplied Chat opener needs only the legacy bot lookup.
  const host = { bots: { ...runtime.bots, list: () => [legacy] } } as unknown as OrcaRuntimeService
  expect(await ensureBotHome(host, bot.id, async () => 'original')).toEqual({
    surface: 'chat',
    sessionId: 'original',
    generation: 0
  })
  expect(terminal.openBotTerminal).not.toHaveBeenCalled()
})
