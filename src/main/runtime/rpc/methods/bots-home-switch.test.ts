import { beforeEach, expect, it, vi } from 'vitest'
import type { RpcContext } from '../core'
import { DESKTOP_RPC_CALLER, LOCAL_CLI_RPC_CALLER } from '../callers/rpc-caller-identity'
import { host } from './bots-create.test-fixture'
import { updateBot } from './bots-update'
import { RpcDispatcher } from '../dispatcher'
import { BOT_KICKOFF_METHODS } from './bots-kickoff'

const retire = vi.hoisted(() => vi.fn())
const open = vi.hoisted(() => vi.fn())
vi.mock('../../../bots/bot-home-surface', () => ({
  replaceBotHome: async (_runtime: unknown, _bot: unknown, save: () => Promise<unknown>) => {
    await retire()
    return save()
  },
  ensureBotHome: open
}))
vi.mock('../../../bots/bot-home-inbox', () => ({ wakeBotHomeInbox: vi.fn() }))

beforeEach(() => {
  retire.mockReset().mockResolvedValue(undefined)
  open.mockReset()
})

it('opens a terminal only for the owner and never exposes its process identity', async () => {
  const { runtime } = host('source')
  const dispatcher = new RpcDispatcher({ runtime, methods: BOT_KICKOFF_METHODS })
  const request = {
    id: 'open',
    authToken: 'fixture',
    method: 'bots.home.open',
    params: { botId: 'atlas', requestId: 'first' }
  }
  const target = {
    surface: 'tui',
    worktreeId: 'home',
    paneKey: 'pane',
    handle: 't1',
    generation: 3
  }
  open.mockResolvedValue({ ...target, incarnation: 'private' })
  const refused = await dispatcher.dispatch(request, { caller: LOCAL_CLI_RPC_CALLER })
  expect(refused.ok).toBe(false)
  expect(open).not.toHaveBeenCalled()
  const answer = await dispatcher.dispatch(request, { caller: DESKTOP_RPC_CALLER })
  expect(answer.ok && answer.result).toEqual(target)
})

async function setup() {
  const { bots, runtime, call } = host('source')
  await call('bots.create', { agent: 'omp', name: 'Atlas' })
  const [bot] = bots.list()
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: update uses only the fixture runtime and desktop identity.
  const context = { runtime, caller: DESKTOP_RPC_CALLER } as RpcContext
  const switchTo = (surface: 'chat' | 'tui', generation?: number) =>
    updateBot(
      {
        botId: bot.id,
        updates: { surface },
        ...(generation === undefined ? {} : { confirmClose: true, expectedGeneration: generation })
      },
      context
    )
  return { bots, switchTo }
}

it('keeps the saved surface when the owner cancels or the old process cannot be stopped', async () => {
  const { bots, switchTo } = await setup()
  await expect(switchTo('tui')).rejects.toThrow('close_required')
  expect(retire).not.toHaveBeenCalled()
  retire.mockRejectedValueOnce(new Error('Exit not confirmed'))
  await expect(switchTo('tui', 0)).rejects.toThrow('Exit not confirmed')
  expect(bots.list()[0].surface ?? 'chat').toBe('chat')
  expect(bots.list()[0].generation ?? 0).toBe(0)
})

it('serializes competing owners and rejects stale confirmations before retiring the new Home', async () => {
  const { bots, switchTo } = await setup()
  const [first, stale] = await Promise.allSettled([switchTo('tui', 0), switchTo('chat', 0)])
  expect(first.status).toBe('fulfilled')
  expect(stale).toMatchObject({ status: 'rejected', reason: { message: 'conflict' } })
  expect(bots.list()[0]).toMatchObject({ surface: 'tui', generation: 1 })
  expect(retire).toHaveBeenCalledTimes(1)
  await switchTo('chat', 1)
  expect(bots.list()[0].surface ?? 'chat').toBe('chat')
  expect(bots.list()[0].generation).toBe(2)
})
