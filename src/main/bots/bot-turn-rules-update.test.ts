import { expect, it, vi } from 'vitest'
import { botRulesBlock } from './bot-preamble'
import { HELD_BOT_RULES, TAKEN } from './bot-turn-rules.test-fixture'
import {
  botLaunchedTurnRules,
  botRulesKey,
  type BotTurnRules,
  withBotRulesUpdate
} from './bot-turn-rules-update'

it('sends only a short name change until recorded, preserving other turn updates', () => {
  let state = botLaunchedTurnRules(HELD_BOT_RULES)
  const keep = (rules: BotTurnRules) => {
    state = rules
  }
  const plan = { text: 'New memory', given: vi.fn() }
  const renamed = () => withBotRulesUpdate({ ...state, name: 'River' }, undefined, plan, keep)
  const update = renamed()
  expect(update?.text).toContain('Your name is River')
  expect(update?.text).toContain(plan.text)
  expect(update?.text).not.toContain('## Tools')
  expect(update?.text).not.toContain('## Rules')
  expect(update?.text.length).toBeLessThan(200)
  expect(update?.instructionsKey).not.toBe(state.recorded)
  update?.given({ instructionsRecorded: false })
  const retry = renamed()
  expect(retry?.text).toBe(update?.text)
  retry?.given(TAKEN)
  expect(plan.given).toHaveBeenCalledWith(TAKEN)
  expect(state.recorded).toBe(update?.instructionsKey)
  expect(renamed()).toBe(plan)
})

it('recognizes an offline rename on resume, but sends the whole block after a rewind', () => {
  const resumed = botLaunchedTurnRules({ ...HELD_BOT_RULES, delivered: false, name: 'River' })
  const rename = withBotRulesUpdate(resumed, resumed.recorded, null, vi.fn())
  expect(rename?.text).toContain('Your name is River')
  expect(rename?.text).not.toContain(resumed.block)
  const rewind = withBotRulesUpdate(resumed, null, null, vi.fn())
  expect(rewind?.text).toContain(resumed.block)
  expect(rewind?.instructionsKey).toBe(rename?.instructionsKey)
})

it('replaces the full block when its contents change along with the name', () => {
  const block = botRulesBlock('omp')
  const resumed = botLaunchedTurnRules({
    ...HELD_BOT_RULES,
    block,
    delivered: false,
    name: 'River'
  })
  const update = withBotRulesUpdate(resumed, resumed.recorded, null, vi.fn())
  expect(update?.text).toContain('Your name is River')
  expect(update?.text).toContain(block)
  expect(update?.instructionsKey).toBe(botRulesKey(resumed))
  expect(update?.instructionsKey?.length).toBeLessThanOrEqual(128)
})
