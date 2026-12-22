import { expect, it, onTestFinished, vi } from 'vitest'
import { OWNER_ACTS_FOR } from '../../shared/bots/bot-acts-for'
import { OrcaRuntimeService } from '../runtime/orca-runtime'
import { OrchestrationDb } from '../runtime/orchestration/db/orchestration-db'
import { botMessageBody } from './bot-run-message-body'
import { createBotTurnContext } from './bot-turn-context'
import { HELD_BOT_RULES, TAKEN } from './bot-turn-rules.test-fixture'
import { NOTHING_LIVE_KEY } from './bot-active-work'
import { makeTestBot } from './bot.test-fixture'

const { endedTurnCount, readBotChats } = vi.hoisted(() => ({
  endedTurnCount: vi.fn(async () => 4),
  readBotChats: vi.fn(async () => [])
}))
vi.mock(import('../runtime/rpc/methods/bots-chats'), async (original) => ({
  ...(await original()),
  readBotChats
}))
vi.mock('./bot-chat-session', () => ({
  requireStructuredHost: async () => ({
    journalReads: async () => ({ endedTurnCount })
  })
}))

vi.mock('./bot-active-work-read', () => ({
  readBotActiveWork: async () => ({
    key: NOTHING_LIVE_KEY,
    text: 'No live workers.',
    needsYou: [{ number: 7, key: 'event-1', chatId: 'home', line: '#7 "Which release?"' }]
  })
}))

it.each(['plan', 'launchUpdate'] as const)(
  '%s keeps Needs you prompts for the owner even when an automation takes the fifth turn',
  async (route) => {
    const db = new OrchestrationDb(':memory:')
    onTestFinished(() => db.close())
    db.recordBotConversationActsFor('home', { actsFor: [...OWNER_ACTS_FOR] })
    const runtime = new OrcaRuntimeService(null)
    runtime.setOrchestrationDb(db)
    vi.spyOn(runtime.bots, 'list').mockReturnValue([makeTestBot({ id: 'scout' })])
    const context = createBotTurnContext(
      { readText: async () => null, replaceText: async () => false, writeText: async () => false },
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      runtime.botSessions.turnNote
    )
    context.launched(
      'home',
      'scout',
      'scout',
      { soul: null, memory: null },
      true,
      HELD_BOT_RULES,
      false
    )
    context.linkedSkillsLaunched('home', 'Updated project skills', false)
    const reply = botMessageBody('ship it')
    const fifth = await context[route]?.('home', reply)
    expect(fifth?.text).not.toContain('clearly still unanswered')
    expect(fifth?.text).toContain('#7 "Which release?"')

    const run = botMessageBody('check', {
      automationRun: {
        runId: 'run-1',
        automation: {
          id: 'auto-1',
          name: 'Check',
          enabled: true,
          nextRunAt: 0,
          updatedAt: 0,
          dtstart: 0,
          rrule: 'FREQ=DAILY',
          workspaceId: 'scout'
        },
        trigger: 'scheduled',
        instructionsLength: 5
      }
    })
    const automated = await context[route]?.('home', run)
    expect(automated?.text).toContain('Updated project skills')
    expect(automated?.text).not.toContain('#7 "Which release?"')
    automated?.given(TAKEN)

    const owner = await context.plan('home', reply)
    expect(owner?.text).toContain('#7 "Which release?"')
    expect(owner?.text).not.toContain('Updated project skills')
    owner?.given(TAKEN)
    expect(await context.plan('home', reply)).toBeNull()
    expect(endedTurnCount).not.toHaveBeenCalled()
    expect(readBotChats).not.toHaveBeenCalled()
  }
)
