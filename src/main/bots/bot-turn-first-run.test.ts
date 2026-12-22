import { basename } from 'node:path'
import { expect, it } from 'vitest'
import { starterSoul } from '../../shared/bot-soul'
import { proposalSoul } from '../../shared/bots/bot-proposal'
import { botFirstRun } from './bot-first-run'
import { newBotRecord } from './bot-new-record'
import { BOT_FIRST_RUN_RULES } from './bot-preamble'
import { botMessageBody } from './bot-run-message-body'
import { createBotTurnContext } from './bot-turn-context'
import { HELD_BOT_RULES } from './bot-turn-rules.test-fixture'

const message = botMessageBody('Is the build green?')

function home(soul: string | null, setup: boolean) {
  const bot = {
    ...newBotRecord({ name: 'Scout' }, 1, setup ? { templateId: 'ci-failures' } : {}),
    chatSessionId: 'home'
  }
  const context = createBotTurnContext(
    {
      readText: async (path) => (basename(path) === 'SOUL.md' ? soul : ''),
      replaceText: async () => false,
      writeText: async () => false
    },
    botFirstRun(
      () => bot,
      async () => {}
    )
  )
  context.launched('home', bot.id, 'scout', { soul, memory: '' }, true, HELD_BOT_RULES, false)
  return context
}

it('adds no onboarding instructions to an ordinary first owner message or mail', async () => {
  const context = home(starterSoul('Scout'), false)
  expect(await context.plan('home', message)).toBeNull()
  expect(await context.launchUpdate?.('home', message)).toBeNull()
})

it.each([
  { kind: 'missing or unreadable', soul: null },
  { kind: 'starter', soul: starterSoul('Scout') },
  { kind: 'purpose', soul: proposalSoul('Scout', { purpose: 'Report release status.' }) },
  { kind: 'custom', soul: '# Scout\n\nI triage the queue.\n\n## Nightly\nRead issues.' }
])('keeps setup independent of a $kind SOUL.md', async ({ soul }) => {
  const context = home(soul, true)
  for (const route of ['plan', 'launchUpdate'] as const) {
    const plan = await context[route]?.('home', message)
    expect(plan?.text).toContain(BOT_FIRST_RUN_RULES)
    expect(plan?.text).not.toMatch(/Then write SOUL\.md|append[^\n]*How I work/i)
  }
})
