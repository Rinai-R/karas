import { readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { create, host, sendToChat, template } from './bots-create.test-fixture'
import { proposalSoul } from '../../../../shared/bots/bot-proposal'
import { starterSoul } from '../../../../shared/bot-soul'

it('leaves ordinary and purpose-seeded homes ready for the first owner message', async () => {
  const { bots, call, home } = host('source')
  const seed = { purpose: 'Report release status.' }
  await call('bots.create', { name: 'Scout' })
  await call('bots.create', { ...create, seed })
  const records = bots.list()
  expect(records).toHaveLength(2)
  for (const bot of records) {
    expect(bot.chatSessionId).toBeNull()
    expect(bot.firstRun).toBeUndefined()
    const soul = await readFile(join(home, bot.folder, 'SOUL.md'), 'utf8')
    expect(soul).toBe(bot.name === 'Scout' ? starterSoul(bot.name) : proposalSoul(bot.name, seed))
  }
  expect(sendToChat).not.toHaveBeenCalled()
})

it.each([
  { setup: { handOff: [{ id: 'ws-1', name: 'Release' }] }, content: 'Release (id:ws-1)' },
  { setup: { importFrom: { app: 'export', path: 'archive', name: 'Scout' } }, content: 'archive' },
  { setup: { fromTemplate: template.fromTemplate }, content: 'import/shared-setup.json' }
])('sends one explicit setup turn for $content', async ({ setup, content }) => {
  const { bots, call } = host('source')
  await call('bots.create', { ...create, ...setup })
  const [bot] = bots.list()
  expect(bot.firstRun).toBe(true)
  expect(sendToChat).toHaveBeenCalledOnce()
  expect(sendToChat).toHaveBeenCalledWith(
    bot.id,
    'owner',
    expect.stringContaining(content),
    'bot-created'
  )
})

it('keeps archived private excerpts out of later team shares after Home is replaced', async () => {
  const { bots, call } = host('source')
  await call('bots.create', { name: 'Atlas' })
  const [bot] = bots.list()
  await bots.setHome(bot.id, 'owner', { sessionId: 'original', agent: bot.agent })
  await bots.protectKnowledgeHistory(bot.id, 'original')
  await bots.setHome(bot.id, 'owner', { sessionId: 'replacement', agent: bot.agent })
  await expect(
    bots.update(bot.id, {
      shares: [{ kind: 'invite', email: 'invite@example.org', shareId: 'invite', addedAt: 1 }]
    })
  ).rejects.toThrow('separate bot')
  expect(bots.list()[0].shares).toBeUndefined()
})

it('leaves the first turn to the workspace takeover', async () => {
  const { bots, call } = host('source')
  await call('bots.create', { ...create, takingOver: true })
  expect(bots.list()[0].firstRun).toBe(true)
  expect(sendToChat).not.toHaveBeenCalled()
})
