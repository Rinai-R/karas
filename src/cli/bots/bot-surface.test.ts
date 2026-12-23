import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  BOT_TOOLS_TOKEN_ENV,
  KARAS_AGENT_SESSION_ID_ENV
} from '../../shared/agent-session/lifecycle/launch/agent-session-caller-env'
import {
  BotCreateOfferRequest,
  BotOwnerConfirmation,
  BotOwnerCreate,
  BotOwnerUpdate
} from '../../shared/rpc-contract/bots-params'
import { proposalCreateParams } from '../../shared/bots/bot-proposal'
import {
  BotInboxAck,
  BotInboxRead,
  BotInboxReply
} from '../../shared/rpc-contract/bots-inbox-params'
import { normalizeCommandPositionals, parseArgs, validateCommandAndFlags } from '../arguments/args'
import { dispatch } from '../dispatch/dispatch'
import { RuntimeClient } from '../runtime/client'
import { RuntimeClientError } from '../runtime/connection/types'
import { BOT_COMMAND_SPECS } from '../specs/bot'

const id = 'fcf6b42d-943d-40b3-86fa-afbf8ce036de'
const approval = '46a9b3a1-c159-48c5-a561-cb9acf109074'
const receipt = 'b'.repeat(64)

function commands(respond: (method: string, params: unknown) => unknown, remote = false) {
  const client = new RuntimeClient('/', 1000, null, remote ? 'remote' : null)
  vi.spyOn(client, 'call').mockImplementation(async (method, params) => ({
    id: method,
    ok: true,
    _meta: { runtimeId: 'local' },
    result: respond(method, params)
  }))
  const output = vi.spyOn(console, 'log').mockImplementation(() => {})
  return async (...args: string[]) => {
    const parsed = normalizeCommandPositionals(
      BOT_COMMAND_SPECS,
      parseArgs(['bot', ...args, '--json'], undefined, BOT_COMMAND_SPECS)
    )
    validateCommandAndFlags(BOT_COMMAND_SPECS, parsed)
    await dispatch(parsed.commandPath, { flags: parsed.flags, client, cwd: '/', json: true })
    return JSON.parse(output.mock.lastCall![0]).result
  }
}

beforeEach(() => {
  vi.stubEnv(BOT_TOOLS_TOKEN_ENV, undefined)
  vi.stubEnv(KARAS_AGENT_SESSION_ID_ENV, undefined)
})
afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllEnvs()
})

describe('bot Home CLI', () => {
  it('returns the committed Home and tells the owner which generation needs confirmation', async () => {
    const bot = { id, name: 'Reviewer', agent: 'omp', surface: 'tui', generation: 4 }
    const run = commands((method, params) => {
      switch (method) {
        case 'bots.list':
          return { botTui: true, bots: [bot] }
        case 'bots.owner.confirm':
          BotOwnerConfirmation.parse(params)
          return { ownerConfirmation: approval }
        case 'bots.create': {
          const { ownerConfirmation, ...create } = BotOwnerCreate.parse(params)
          if (
            ownerConfirmation !== approval ||
            create.surface !== 'tui' ||
            create.agent !== 'omp'
          ) {
            throw new Error('Unapproved creation')
          }
          return { bot }
        }
        case 'bots.update': {
          const update = BotOwnerUpdate.parse(params)
          if (update.ownerConfirmation !== approval || update.botId !== id) {
            throw new Error('Unapproved update')
          }
          if (!update.confirmClose) {
            throw new RuntimeClientError('invalid_argument', 'close_required')
          }
          if (update.expectedGeneration !== 4) {
            throw new RuntimeClientError('invalid_argument', 'conflict')
          }
          return { bot: { ...bot, ...update.updates, generation: 5 } }
        }
        default:
          throw new Error(method)
      }
    })
    const created = await run('create', '--name', 'Reviewer', '--agent', 'omp', '--surface', 'tui')
    expect(created).toMatchObject({ surface: 'tui', generation: 4 })
    expect(JSON.stringify(created)).not.toContain(approval)
    const update = ['update', id, '--surface', 'chat']
    await expect(run(...update)).rejects.toMatchObject({
      data: { reason: 'close_required', generation: 4, surface: 'tui' }
    })
    await expect(run(...update, '--confirm-close')).rejects.toMatchObject({
      code: 'invalid_argument'
    })
    await expect(
      run(...update, '--confirm-close', '--expected-generation', '3')
    ).rejects.toMatchObject({
      data: { reason: 'conflict', generation: 4, surface: 'tui' }
    })
    await expect(
      run(...update, '--confirm-close', '--expected-generation', '4')
    ).resolves.toMatchObject({
      generation: 5,
      surface: 'chat'
    })
  })

  it('keeps existing launch choices when confirming a terminal bot effort change', async () => {
    const bot = {
      id,
      name: 'Reviewer',
      agent: 'omp',
      surface: 'tui',
      generation: 0,
      launch: { model: 'fixture/model', options: { effort: 'low' } }
    }
    const run = commands((method, input) => {
      if (method === 'bots.list') {
        return { botTui: true, bots: [bot] }
      }
      if (method === 'bots.owner.confirm') {
        BotOwnerConfirmation.parse(input)
        return { ownerConfirmation: approval }
      }
      const update = BotOwnerUpdate.parse(input)
      if (
        !update.confirmClose ||
        update.expectedGeneration !== 0 ||
        update.ownerConfirmation !== approval
      ) {
        throw new RuntimeClientError('invalid_argument', 'close_required')
      }
      return { bot: { ...bot, ...update.updates, generation: 1 } }
    })
    const set = ['set', '--bot', 'Reviewer', '--effort', 'high']
    await expect(run(...set)).rejects.toMatchObject({
      data: { reason: 'close_required', generation: 0, surface: 'tui' }
    })
    await expect(
      run(...set, '--confirm-close', '--expected-generation', '0')
    ).resolves.toMatchObject({
      bot: { launch: { model: 'fixture/model', options: { effort: 'high' } } },
      generation: 1,
      surface: 'tui'
    })
  })

  it('prevents writes to hosts that would strip a surface and refuses direct bot creation', async () => {
    const run = commands((method) => {
      if (method !== 'bots.list') {
        throw new Error('Unexpected write')
      }
      return { bots: [] }
    })
    const create = ['create', '--name', 'Reviewer', '--surface', 'tui']
    await expect(run(...create)).rejects.toMatchObject({ code: 'incompatible_runtime' })
    await expect(run(...create, '--agent', 'codex')).rejects.toMatchObject({
      code: 'invalid_argument'
    })
    vi.stubEnv(BOT_TOOLS_TOKEN_ENV, 'bot-run')
    await expect(run(...create)).rejects.toMatchObject({ code: 'owner_confirmation_required' })
    vi.stubEnv(KARAS_AGENT_SESSION_ID_ENV, 'chat')
    await expect(run(...create, '--offer', '--purpose', 'Review changes.')).rejects.toMatchObject({
      code: 'incompatible_runtime'
    })
  })

  it('keeps proposals on cards without requesting authority to create', async () => {
    vi.stubEnv(KARAS_AGENT_SESSION_ID_ENV, 'chat')
    const run = commands((method, params) => {
      if (method === 'bots.list') {
        return { bots: [], botTui: true }
      }
      if (method === 'bots.createOffer') {
        const proposed = BotCreateOfferRequest.parse(params)
        return {
          offered: true,
          card: proposalCreateParams(proposed, 'omp', { templatePackages: true })
        }
      }
      throw new Error('Unexpected owner action')
    })
    const offer = await run(
      'create',
      '--offer',
      '--name',
      'Reviewer',
      '--purpose',
      'Reviews',
      '--surface',
      'tui'
    )
    expect(offer.card).toEqual({
      name: 'Reviewer',
      agent: 'omp',
      surface: 'tui',
      seed: { purpose: 'Reviews' }
    })
  })
})

it('reads paged inbox content without leaking a credential or exposing a receipt before the tail', async () => {
  const run = commands((method, input) => {
    if (method === 'bots.inbox.read') {
      const request = BotInboxRead.parse(input)
      if (request.botToken !== 'local-run') {
        throw new Error('Wrong bot')
      }
      const header = { id, messageId: 'msg', source: 'automation' }
      return request.cursor === 'next'
        ? { ...header, receipt, body: 'last line' }
        : { ...header, body: 'first\nline\u001b', nextCursor: 'next' }
    }
    const request =
      method === 'bots.inbox.ack' ? BotInboxAck.parse(input) : BotInboxReply.parse(input)
    if (request.botToken !== 'local-run' || request.id !== id) {
      throw new Error('Wrong recipient')
    }
    return { id: request.id, acceptedAt: 12 }
  })
  await expect(run('inbox', 'read', id)).rejects.toMatchObject({ code: 'invalid_argument' })
  vi.stubEnv(BOT_TOOLS_TOKEN_ENV, 'local-run')
  const first = await run('inbox', 'read', id)
  expect(first).toEqual({
    id,
    messageId: 'msg',
    source: 'automation',
    body: 'first\nline\u001b',
    nextCursor: 'next'
  })
  const last = await run('inbox', 'read', id, '--cursor', first.nextCursor)
  expect(last).toMatchObject({ body: 'last line', receipt })
  expect(Object.keys(last).at(-1)).toBe('receipt')
  await expect(run('inbox', 'ack', id, '--receipt', last.receipt)).resolves.toEqual({
    id,
    acceptedAt: 12
  })
  await expect(run('inbox', 'reply', id, '--reply', 'Done')).resolves.toEqual({
    id,
    acceptedAt: 12
  })
})

it('keeps a local inbox token off remote transports', async () => {
  vi.stubEnv(BOT_TOOLS_TOKEN_ENV, 'local-run')
  const run = commands(() => {
    throw new Error('Leaked local grant')
  }, true)
  await expect(run('inbox', 'read', id)).rejects.toMatchObject({ code: 'invalid_argument' })
})
