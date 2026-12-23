import { readFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { proposalCreateParams } from '../../shared/bots/bot-proposal'
import { readPersistedState } from '../persistence/persistence-test-harness'
import { host, sendToChat } from '../runtime/rpc/methods/bots-create.test-fixture'

const terminal = { name: 'Reviewer', surface: 'tui', agent: 'omp' } as const

describe('bot Home persistence', () => {
  it('stores a Terminal bot once per accepted card and keeps the choice across restart', async () => {
    const { bots, call, store, home } = host('source')
    const proposer = await bots.create({ name: 'Scout' })
    const request = proposalCreateParams({ ...terminal, purpose: 'Review.' }, 'omp', {
      fromOffer: { botId: proposer.id, offerId: 'review-card' },
      templatePackages: true
    })
    await Promise.all([call('bots.create', request), call('bots.create', request)])
    expect(sendToChat).not.toHaveBeenCalled()
    await store.freezeWritesAsync()
    const listing = host('source').bots.listing()
    expect(listing.botTui).toBe(true)
    expect(listing.bots).toHaveLength(2)
    const made = listing.bots.find((bot) => bot.id !== proposer.id)
    expect(made).toMatchObject({ ...terminal, generation: 0, chatSessionId: null })
    const path = join(home, made!.folder, 'bot.json')
    expect(JSON.parse(await readFile(path, 'utf8'))).toMatchObject({ ...terminal, generation: 0 })
  })

  it('rejects stale concurrent switches and persists the winner before acknowledging it', async () => {
    const { bots, store, home } = host('source')
    const bot = await bots.create({ name: 'Scout' })
    const first = bots.update(bot.id, { surface: 'tui' }, 0)
    const second = bots.update(bot.id, { agent: 'codex' }, 0)
    await expect(first).resolves.toMatchObject({ surface: 'tui', generation: 1 })
    await expect(second).rejects.toThrow('conflict')
    const writes = vi.spyOn(store, 'saveBot')
    await bots.update(bot.id, { surface: 'tui' }, 1)
    expect(writes).not.toHaveBeenCalled()
    const profile = readPersistedState(join(dirname(home), 'karas-data.json'))
    expect(profile.bots?.[0]).toMatchObject({ surface: 'tui', agent: 'claude', generation: 1 })
    await expect(bots.update(bot.id, { name: 'Inspector' })).resolves.toMatchObject({
      surface: 'tui',
      generation: 1
    })
    await expect(bots.update(bot.id, { surface: 'chat' }, 1)).resolves.toMatchObject({
      surface: 'chat',
      generation: 2
    })
  })

  it('restores the profile and folder after a failed switch checkpoint', async () => {
    const { bots, store, home } = host('source')
    const bot = await bots.create(terminal)
    vi.spyOn(store, 'flushPendingOrThrowAsync').mockRejectedValueOnce(new Error('disk full'))
    await expect(bots.update(bot.id, { surface: 'chat', name: 'Scout' }, 0)).rejects.toThrow(
      'disk full'
    )
    expect(bots.list()[0]).toMatchObject({ ...terminal, generation: 0 })
    const path = join(home, bot.folder, 'bot.json')
    expect(JSON.parse(await readFile(path, 'utf8'))).toMatchObject({ ...terminal, generation: 0 })
    const workspace = store.getFolderWorkspaces().find(({ id }) => id === bot.folderWorkspaceId)
    expect(workspace?.name).toBe(terminal.name)
  })

  it('refuses unsupported agents before allocation and late Chat writes after switching', async () => {
    const { bots, createFolderWorkspace } = host('source')
    await expect(bots.create({ ...terminal, agent: 'codex' })).rejects.toThrow('Terminal requires')
    expect(createFolderWorkspace).not.toHaveBeenCalled()
    const bot = await bots.create(terminal)
    await expect(
      bots.setHome(bot.id, 'owner', { sessionId: 'late-chat', agent: 'codex' }, 'codex')
    ).rejects.toThrow('surface_requires_terminal')
    expect(bots.list()[0]).toMatchObject({ ...terminal, generation: 0, chatSessionId: null })
  })
})
