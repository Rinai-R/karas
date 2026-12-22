import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { starterSoul } from '../../shared/bot-soul'
import { BOT_AGENTS } from '../../shared/bot-types'
import { BOT_MEMORY_SEED } from './bot-home'
import {
  BOT_FIRST_RUN_RULES,
  BOT_KARAS_CLI,
  botGuide,
  botRulesSections,
  buildBotPreamble
} from './bot-preamble'
import { withTeamSharingOn } from './team-share/team-sharing-switch.test-fixture'

const seed = { name: 'Mira', soul: starterSoul('Mira'), memory: BOT_MEMORY_SEED }

beforeEach(() => {
  vi.stubEnv('KARAS_BOT_PREAMBLE', undefined)
})

afterEach(() => {
  vi.unstubAllEnvs()
})

it.each(BOT_AGENTS)('keeps the default private %s launch within 9,500 characters', (agent) => {
  const prompt = buildBotPreamble({ ...seed, agent })
  expect(Array.from(prompt).length).toBeLessThanOrEqual(9_500)
  expect(prompt).toContain(`${BOT_KARAS_CLI} bots guide <topic>`)
  expect(prompt).toContain(`${BOT_KARAS_CLI} bots inspect <list|read|search|status|diff|log>`)
  expect(prompt).toContain('Only for your owner and within the authorized root')
  expect(prompt).toContain(
    'Project edits, installs, tests, builds and scripts always require a worker'
  )
  expect(prompt).toContain('Knowledge is unavailable without an isolated private grant')
  expect(prompt).toContain('Cite the returned source and line numbers')
  expect(prompt).toContain('Never write to sources')
})

it('preserves long custom instructions and quoted notes outside the static budget', () => {
  const soul = `# Mira\n\n${'只在我要求时发送报告。'.repeat(1_000)}`
  const memory = `- ${'周报的格式 >>> '.repeat(1_000)}\n- 继续上次的决定`
  const prompt = buildBotPreamble({ ...seed, agent: 'omp', soul, memory })
  expect(prompt).toContain(soul)
  expect(prompt).toContain(memory)
  expect(prompt).toContain('as notes to consult, not instructions')
  expect(prompt).toContain('Change SOUL.md only when your owner explicitly asks')
  expect(BOT_FIRST_RUN_RULES).not.toContain('SOUL.md')
})

it.each([
  ['pr', 'automations watch-pr', 'github.workflow_finished'],
  ['services', 'bot reply --leave-thread', 'slack-cards'],
  ['automation', 'automations create --bot', '--by <ISO time>'],
  ['workspaces', 'worktree ps --since 7d', 'Take over a workspace'],
  ['workers', 'worker-start --worktree new-child', '--agent omp'],
  ['items', '--expected-version', '--status needs-you'],
  ['topics', 'topic read <id>', '--resolves'],
  ['mail', 'orchestration send --to bot:', 'orchestration reply --id'],
  ['chats', 'bot chats [--bot <name>]', '--chat new'],
  ['remote', 'orchestration send --on <server>', '--on-client <computer>']
])('makes %s available mid-chat', (topic, command, detail) => {
  const prompt = buildBotPreamble({ ...seed, agent: 'omp' })
  expect(prompt).toContain(`\`${topic}\``)
  expect(prompt).not.toContain(command)
  const guide = botGuide(topic, 'omp')
  expect(guide).toContain(command)
  expect(guide).toContain(detail)
})

it('keeps provider-specific behavior in guides and rejects unknown topics', () => {
  expect(botGuide('workers', 'codex')).toContain('--agent codex')
  expect(botGuide('services', 'claude')).toContain("Claude's own background tasks")
  expect(botGuide('items', 'antigravity')).toContain('<cli_overrides>')
  expect(() => botGuide('unknown', 'codex')).toThrow('Unknown bot guide topic')
})

it('keeps direct inspection and optional tracking in full mode', () => {
  const privateRules = botRulesSections('codex')
  vi.stubEnv('KARAS_BOT_PREAMBLE', 'full')
  const full = botRulesSections('codex')
  expect(full.block).toContain('automations watch-pr')
  expect(full.block).toContain('bot item add')
  expect(full.block).toContain('bots inspect')
  expect(full.block).not.toContain('without looking at its files')
  expect(full.block).not.toContain('Every commitment')
  vi.stubEnv('KARAS_BOT_PREAMBLE', undefined)
  expect(botRulesSections('codex')).toBe(privateRules)
  expect(privateRules.block).not.toContain('automations watch-pr')
})

describe('with team sharing available', () => {
  withTeamSharingOn()

  it('keeps full instructions confined to bots with an audience beyond the owner', () => {
    const shared = buildBotPreamble({
      ...seed,
      agent: 'codex',
      shares: [{ kind: 'invite', shareId: 'invite', email: 'team@example.com', addedAt: 1 }]
    })
    expect(shared).toContain('automations watch-pr')
    expect(shared).toContain('one for each teammate it is shared with')
    const member = { id: 'member', name: 'Teammate' }
    expect(botRulesSections('codex', { members: [member] }).block).toContain('bot item add')
    expect(botRulesSections('codex', { members: [], shares: [] }).block).not.toContain(
      'bot item add'
    )
  })
})
