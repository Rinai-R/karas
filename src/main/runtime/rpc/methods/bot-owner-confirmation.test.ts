import { afterEach, describe, expect, it, vi } from 'vitest'
import { BotOwnerConfirmation, BotOwnerUpdate } from '../../../../shared/rpc-contract/bots-params'
import { LOCAL_CLI_RPC_CALLER } from '../callers/rpc-caller-identity'
import { OWNER_RPC_CALLER_SCOPE } from '../callers/rpc-caller-scope'
import { host } from './bots-create.test-fixture'
import {
  BOT_OWNER_CONFIRM_METHOD,
  installBotOwnerPrompt,
  requireBotOwner
} from './bot-owner-confirmation'

const cli = { caller: LOCAL_CLI_RPC_CALLER, callerScope: OWNER_RPC_CALLER_SCOPE }
const create = {
  method: 'bots.create',
  params: { name: 'Reviewer', agent: 'omp', surface: 'tui' }
} as const
const required = 'owner_confirmation_required'

afterEach(() => {
  vi.restoreAllMocks()
})

describe('local bot owner approval', () => {
  it('requires a visible approval channel and rejects session claims, plugins and paired agents', async () => {
    const { runtime, rpc, bots } = host('source')
    const request = BotOwnerConfirmation.parse(create)
    const confirm = BOT_OWNER_CONFIRM_METHOD.handler
    await expect(confirm(request, { ...cli, runtime })).rejects.toThrow(required)
    await expect(
      rpc('bots.create', { ...create.params, callerSessionId: 'owner' }, cli)
    ).resolves.toMatchObject({ ok: false, error: { message: required } })
    installBotOwnerPrompt(runtime, async () => 'allowed')
    await expect(confirm(request, { runtime })).rejects.toThrow(required)
    await expect(
      confirm(request, { runtime, ...cli, plugin: { key: 'test', name: 'Plugin' } })
    ).rejects.toThrow(required)
    await expect(
      confirm(request, {
        runtime,
        ...cli,
        callerScope: { kind: 'bot-share', accountId: 'a', botId: 'b' }
      })
    ).rejects.toThrow(required)
    await expect(
      confirm(request, {
        runtime,
        caller: { kind: 'paired-device', deviceId: 'phone', agent: true },
        pairedDeviceId: 'phone',
        callerScope: { kind: 'mobile' }
      })
    ).rejects.toThrow(required)
    expect(BotOwnerConfirmation.safeParse({ ...create, botToken: 'caller' }).success).toBe(false)
    expect(bots.list()).toEqual([])
  })

  it('grants one exact create on one runtime and keeps the grant out of the saved bot', async () => {
    const { runtime, rpc, bots } = host('source')
    const other = host('destination')
    const confirm = () =>
      BOT_OWNER_CONFIRM_METHOD.handler(BotOwnerConfirmation.parse(create), { ...cli, runtime })
    installBotOwnerPrompt(runtime, async () => 'cancelled')
    await expect(confirm()).rejects.toThrow('owner_confirmation_declined')
    installBotOwnerPrompt(runtime, async () => 'allowed')
    const changed = { ...create.params, ...(await confirm()), projectId: 'private' }
    await expect(rpc('bots.create', changed, cli)).resolves.toMatchObject({
      ok: false,
      error: { message: required }
    })
    const approved = { ...create.params, ...(await confirm()) }
    await expect(other.rpc('bots.create', approved, cli)).resolves.toMatchObject({ ok: false })
    const results = await Promise.all([
      rpc('bots.create', approved, cli),
      rpc('bots.create', approved, cli)
    ])
    expect(results.filter((result) => result.ok)).toHaveLength(1)
    expect(results).toContainEqual(
      expect.objectContaining({ ok: false, error: expect.objectContaining({ message: required }) })
    )
    expect(bots.list()).toEqual([expect.objectContaining(create.params)])
    expect(bots.list()[0]).not.toHaveProperty('ownerConfirmation')
    expect(other.bots.list()).toEqual([])
  })

  it('authorizes the exact model and effort without permitting unrelated launch edits', async () => {
    const { runtime, bots } = host('source')
    const bot = await bots.create({
      ...create.params,
      launch: { model: 'prior', options: { effort: 'low', fastMode: 'true' } }
    })
    const context = { ...cli, runtime }
    installBotOwnerPrompt(runtime, async () => 'allowed')
    const launch = { model: 'next', options: { effort: 'high', fastMode: 'true' } }
    const params = { botId: bot.id, updates: { launch }, confirmClose: true, expectedGeneration: 0 }
    const confirm = (input: unknown) =>
      BOT_OWNER_CONFIRM_METHOD.handler(
        BotOwnerConfirmation.parse({ method: 'bots.update', params: input }),
        context
      )
    await expect(confirm({ ...params, confirmClose: false })).rejects.toThrow('close_required')
    await expect(confirm({ ...params, updates: { launch: { model: 'next' } } })).rejects.toThrow(
      'Only model and effort'
    )
    const granted = await confirm(params)
    const changed = { ...params, ...granted, updates: { launch: { ...launch, model: 'other' } } }
    expect(() => requireBotOwner('bots.update', changed, context)).toThrow(required)
    const accepted = BotOwnerUpdate.parse({ ...params, ...(await confirm(params)) })
    requireBotOwner('bots.update', accepted, context)
    await expect(
      bots.update(bot.id, accepted.updates, accepted.expectedGeneration)
    ).resolves.toMatchObject({
      launch,
      generation: 1
    })
  })

  it('binds the update to the reviewed generation, close choice, method and expiry', async () => {
    const { runtime, bots } = host('source')
    const bot = await bots.create(create.params)
    const context = { ...cli, runtime }
    const params = { botId: bot.id, updates: { surface: 'chat' }, expectedGeneration: 0 } as const
    const confirm = (input: unknown) =>
      BOT_OWNER_CONFIRM_METHOD.handler(
        BotOwnerConfirmation.parse({ method: 'bots.update', params: input }),
        context
      )
    installBotOwnerPrompt(runtime, async () => 'allowed')
    await expect(confirm({ ...params, expectedGeneration: 1, confirmClose: true })).rejects.toThrow(
      'conflict'
    )
    const approval = await confirm(params)
    expect(() =>
      requireBotOwner('bots.update', { ...params, ...approval, confirmClose: true }, context)
    ).toThrow(required)
    const wrongMethod = await confirm(params)
    expect(() =>
      requireBotOwner('bots.create', { ...create.params, ...wrongMethod }, context)
    ).toThrow(required)
    const expired = await confirm(params)
    vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 60_000)
    expect(() => requireBotOwner('bots.update', { ...params, ...expired }, context)).toThrow(
      required
    )
    const approved = BotOwnerUpdate.parse({ ...params, ...(await confirm(params)) })
    requireBotOwner('bots.update', approved, context)
    expect(() => requireBotOwner('bots.update', approved, context)).toThrow(required)
  })
})
