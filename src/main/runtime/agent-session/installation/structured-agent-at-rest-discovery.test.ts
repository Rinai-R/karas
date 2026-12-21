import { mkdtemp, readdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it } from 'vitest'
import { createClaudeCliFlagSupport } from '../../../claude/cli-capabilities/claude-cli-flag-support'
import { runClaudeListing } from '../../../claude/model-catalog/claude-model-catalog-probe'
import { agentSessionRecordFixture } from '../../../native-chat/testing/agent-session-record-test-fixture'
import {
  claudeAtRestDiscovery,
  codexAtRestSkillRoots,
  visualsSkill
} from './structured-agent-at-rest-discovery'

let stateDirectory: string

beforeEach(async () => {
  stateDirectory = await mkdtemp(join(tmpdir(), 'karas-visual-discovery-'))
})

afterEach(async () => {
  await rm(stateDirectory, { recursive: true, force: true })
})

it('refreshes Claude, Codex and shared skill roots without preparing a scratch directory', async () => {
  const record = agentSessionRecordFixture({ sessionId: 'discovery' })
  const cli = { command: 'claude', cwd: stateDirectory, env: {} }
  const settings = { html: false, openUi: true }
  const deps = {
    stateDirectory,
    nativeChatVisuals: () => settings,
    resolveLaunchArgs: () => [],
    claudeCliFlags: createClaudeCliFlagSupport({
      probe: async () => '2.1.337',
      keyOf: async () => 'claude',
      budgetMs: 500,
      now: () => 0
    })
  }
  const claude = claudeAtRestDiscovery(deps)
  const codex = codexAtRestSkillRoots(deps)
  for (const [html, openUi, names] of [
    [false, true, ['karas-openui']],
    [true, false, ['karas-chat-visuals']],
    [true, true, ['karas-chat-visuals', 'karas-openui']]
  ] as const) {
    settings.html = html
    settings.openUi = openUi
    const [args, roots, shared] = await Promise.all([
      claude(record, cli),
      codex(record),
      visualsSkill(deps, record)
    ])
    expect(args).toContain('--plugin-dir')
    expect(args[args.indexOf('--plugin-dir') + 1]).toBe(shared?.pluginDir)
    expect(roots).toEqual([shared?.skillsRoot])
    expect((await readdir(roots[0])).sort()).toEqual(names)
  }
  settings.html = false
  settings.openUi = false
  expect(await claude(record, cli)).not.toContain('--plugin-dir')
  expect(await codex(record)).toEqual([])
  expect(await visualsSkill(deps, record)).toBeNull()
  expect(await readdir(stateDirectory)).not.toContain('chat-scratch')
})

it('keeps inherited and configured scratch paths out of a Claude listing', async () => {
  const accountHomePath = join(stateDirectory, 'account')
  const result = await runClaudeListing(
    {
      resolveCommand: () => ({ command: 'claude', prefixArgs: [] }),
      resolveAuthPolicy: () => ({ account: 'system', env: {} }),
      resolveInheritedEnv: async () => ({ KARAS_CHAT_SCRATCH_DIR: '/other-chat' }),
      resolveEnv: () => ({ CLAUDE_CODE_USE_BEDROCK: '1', KARAS_CHAT_VISUALS_DIR: '/legacy' }),
      runListing: async (_launch, { inheritedEnv }) => {
        expect(inheritedEnv?.CLAUDE_CONFIG_DIR).toBe(accountHomePath)
        expect(inheritedEnv).not.toHaveProperty('KARAS_CHAT_SCRATCH_DIR')
        expect(inheritedEnv).not.toHaveProperty('KARAS_CHAT_VISUALS_DIR')
        return 'listed'
      }
    },
    { accountHomePath, cwd: stateDirectory, site: 'claude-command-catalog-probe', stdin: '' }
  )
  expect(result).toBe('listed')
})

it('omits both skills for read-only discovery and omits unsupported Claude plugins', async () => {
  const record = agentSessionRecordFixture({ sessionId: 'discovery' })
  const cli = { command: 'claude', cwd: stateDirectory, env: {} }
  const deps = {
    stateDirectory,
    nativeChatVisuals: () => ({ html: true, openUi: true }),
    resolveLaunchArgs: () => []
  }
  const readOnly = { ...deps, readOnlySession: () => 'look-around' as const }
  expect(await codexAtRestSkillRoots(readOnly)(record)).toEqual([])
  expect(await visualsSkill(readOnly, record)).toBeNull()
  expect(await readdir(stateDirectory)).toEqual([])
  expect(await claudeAtRestDiscovery(deps)(record, cli)).not.toContain('--plugin-dir')
})
