import { describe, expect, it } from 'vitest'
import { BotSchema, partitionPersistedBots } from '../bot-types'
import {
  applyBotUpdates,
  BotCreate,
  BotCreateOfferRequest,
  BotHomeOpen,
  BotOwnerConfirmation,
  BotOwnerCreate,
  BotUpdate
} from '../rpc-contract/bots-params'
import { BotRemoteOfferCreateParams } from '../rpc-contract/bot-remote-offer-params'
import { makeTestBot } from './bot.test-fixture'
import { BotCreateOfferSchema, proposalCreateParams } from './bot-proposal'

const botId = 'reviewer'
const create = { name: 'Reviewer', agent: 'omp', surface: 'tui' } as const

describe('bot Home configuration', () => {
  it('keeps legacy Chat records unchanged until the first effective change', () => {
    const legacy = BotSchema.parse(makeTestBot())
    const renamed = applyBotUpdates(legacy, { name: 'Scout' })
    expect(renamed).not.toHaveProperty('surface')
    expect(renamed).not.toHaveProperty('generation')
    expect(applyBotUpdates(renamed, { surface: 'chat' }).generation).toBeUndefined()
    expect(applyBotUpdates(renamed, { surface: 'tui', agent: 'omp' })).toMatchObject({
      surface: 'tui',
      generation: 1
    })
  })

  it('keeps unknown surfaces and damaged generations out of the runnable profile', () => {
    const invalid = [
      { ...makeTestBot(), surface: 'future' },
      { ...makeTestBot(), surface: 'tui' },
      { ...makeTestBot(), generation: -1 }
    ]
    const partition = partitionPersistedBots(invalid, [makeTestBot()])
    expect(partition.bots).toEqual([])
    expect(partition.unreadable).toEqual(invalid)
    expect(() => BotSchema.parse(invalid[0])).toThrow('Update Karas')
  })

  it('accepts an offer on the requested surface and preserves its template package remotely', () => {
    const card = BotCreateOfferSchema.parse({
      botId,
      offerId: 'offer',
      proposal: { ...create, purpose: 'Watch CI.', templateId: 'ci-failures' },
      offeredAt: 1
    })
    const request = proposalCreateParams(card.proposal, 'claude', { templatePackages: true })
    expect(BotRemoteOfferCreateParams.parse(request)).toMatchObject({
      agent: 'claude',
      surface: 'tui',
      fromTemplate: { id: 'ci-failures' }
    })
  })

  it.each([{ agent: 'codex' }, { surface: 'future' }, { surface: null }])(
    'rejects invalid choices across all creation paths (%o)',
    (invalid) => {
      const request = { ...create, ...invalid }
      expect(BotCreate.safeParse(request).success).toBe(false)
      expect(BotOwnerCreate.safeParse(request).success).toBe(false)
      expect(BotRemoteOfferCreateParams.safeParse(request).success).toBe(false)
      expect(
        BotCreateOfferRequest.safeParse({ ...request, callerSessionId: 'chat', purpose: 'Review.' })
          .success
      ).toBe(false)
    }
  )

  it('checks the merged agent and surface without blocking a switch back to Chat', () => {
    const tui = makeTestBot({ ...create, generation: 4 })
    expect(() => applyBotUpdates(tui, { agent: 'codex' })).toThrow('Terminal requires')
    expect(() => applyBotUpdates(makeTestBot(), { surface: 'tui' })).toThrow('Terminal requires')
    expect(applyBotUpdates(tui, { agent: 'codex', surface: 'chat' })).toMatchObject({
      agent: 'codex',
      surface: 'chat',
      generation: 5
    })
  })

  it('invalidates old confirmations once per effective launch or permission change', () => {
    const bot = makeTestBot({ ...create, generation: 4 })
    const launched = applyBotUpdates(bot, { launch: { model: 'model-a' }, permissionMode: null })
    expect(launched.generation).toBe(5)
    const same = applyBotUpdates(launched, { launch: { model: 'model-a' }, surface: undefined })
    expect(same).toMatchObject({ surface: 'tui', generation: 5 })
    expect(applyBotUpdates(same, { permissionMode: 'ask' }).generation).toBe(6)
    expect(applyBotUpdates(same, { launch: null }).generation).toBe(6)
  })

  it('rejects malformed confirmations, generation writes and empty request identities', () => {
    const update = { botId, updates: { surface: 'tui' }, expectedGeneration: 0, confirmClose: true }
    expect(BotUpdate.parse(update)).toEqual(update)
    for (const invalid of [
      { expectedGeneration: -1 },
      { expectedGeneration: 0.5 },
      { confirmClose: 'true' },
      { updates: { generation: 1 } },
      { updates: { surface: 'other' } }
    ]) {
      expect(BotUpdate.safeParse({ ...update, ...invalid }).success).toBe(false)
    }
    expect(BotHomeOpen.safeParse({ botId }).success).toBe(false)
    expect(BotHomeOpen.safeParse({ botId, requestId: ' ' }).success).toBe(false)
    expect(BotHomeOpen.parse({ botId, requestId: 'launch' })).toEqual({
      botId,
      requestId: 'launch'
    })
    expect(
      BotOwnerConfirmation.safeParse({
        method: 'bots.update',
        params: { ...update, updates: { surface: 'tui', permissionMode: 'ask' } }
      }).success
    ).toBe(false)
  })
})
