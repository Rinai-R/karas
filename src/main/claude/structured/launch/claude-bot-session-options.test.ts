import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, expect, it, vi } from 'vitest'
import { claudeProviderHandle } from '../../../../shared/agent-session/lifecycle/provider-handles/agent-session-provider-handle-encoding'
import { agentSessionRecordFixture } from '../../../../shared/agent-session/lifecycle/records/agent-session-record.test-fixture'
import { SessionMcpTools } from '../../../mcp-servers/session-mcp-tools'
import { NO_LINKED_SKILLS } from '../../../native-chat/native-chat-skill-roots'
import { createNativeChatVisualsDelivery } from '../../../native-chat/conversation-files/native-chat-visuals-delivery'
import { createClaudeCliFlagSupport } from '../../cli-capabilities/claude-cli-flag-support'
import { claudeBotSessionOptions } from './claude-bot-session-options'
import { resolveClaudeLaunchFlags } from './claude-structured-launch-flags'
import { claudeStructuredLaunchPart } from './claude-structured-launch-resolution'

const roots: string[] = []

afterEach(() => {
  for (const root of roots.splice(0)) {
    rmSync(root, { recursive: true, force: true })
  }
})

async function launchOptions(version: string | null) {
  const cliFlags = createClaudeCliFlagSupport({
    probe: async () => version,
    keyOf: async () => '/usr/bin/claude\n1\n/repo',
    budgetMs: 500,
    now: () => 0
  })
  const flags = await resolveClaudeLaunchFlags({ cliFlags }, 'session-1', {
    command: '/usr/bin/claude',
    cwd: '/repo',
    env: {}
  })
  const tools = await SessionMcpTools.for(
    { grant: async () => ({ origin: 'http://127.0.0.1:1', token: 'fixture-token' }) },
    { bot: null, agent: 'claude' },
    {
      host: {
        folder: '/host',
        servers: [{ name: 'docs', command: 'docs-mcp', args: [], env: { DOCS_TOKEN: 'fixture' } }]
      }
    }
  )
  return claudeBotSessionOptions({ instructions: async () => null }, [], tools, flags)
}

// On argv the servers' env and headers sit on Claude's command line for any local user to read.
it.each([
  ['2.1.337', 'initialize'],
  ['2.1.326', 'initialize'],
  ['2.1.325', 'argv'],
  [null, 'argv']
] as const)('sends MCP servers to Claude %s over %s', async (version, delivery) => {
  const options = await launchOptions(version)
  expect(options.mcpServers).toHaveProperty('docs')
  expect(options.mcpServersDelivery).toBe(delivery)
})

it.each([true, false])(
  'uses OpenUI with Claude plugin support=%s and no scratch access',
  async (supported) => {
    const root = mkdtempSync(join(tmpdir(), 'claude-openui-'))
    roots.push(root)
    const record = {
      ...agentSessionRecordFixture(),
      provider: 'claude',
      providerHandleChain: [],
      accountHome: { variable: 'CLAUDE_CONFIG_DIR', path: join(root, 'account') }
    }
    const prepare = createNativeChatVisualsDelivery({
      settings: () => ({ html: false, openUi: true }),
      stateDirectory: root,
      logger: { warn: vi.fn(), error: vi.fn() }
    })
    const visuals = await prepare(record.sessionId)
    const { launch, env, inheritedEnvToDelete } = await claudeStructuredLaunchPart({
      resolveLaunchArgs: () => [],
      resolveCommand: () => ({ command: '/usr/bin/claude', prefixArgs: [] }),
      resolveAuthPolicy: () => ({ account: 'system', env: {} }),
      cliFlags: { check: async () => (supported ? 'supported' : 'unknown') }
    })(
      {
        record,
        launchDirectory: async () => root,
        baseEnvironment: async () => ({ KARAS_CHAT_SCRATCH_DIR: '/other' }),
        launchEnv: () => ({ KARAS_CHAT_VISUALS_DIR: '/legacy' }),
        environment: async () => ({}),
        visuals: async () => visuals,
        instructions: async () => 'Keep these instructions.',
        toolServers: async () => SessionMcpTools.none,
        linkedSkills: async () => NO_LINKED_SKILLS,
        ownSkills: async () => [],
        linkedSkillsRefused: () => {},
        commandSettings: () => ({}),
        readOnly: null,
        toolFree: false
      },
      {
        sessionId: record.sessionId,
        workspaceId: record.location.workspaceId,
        hostId: record.location.executionHostId,
        agent: 'claude',
        providerHandle: null
      }
    )
    expect(launch.options.additionalDirectories).toEqual([])
    expect(env).not.toHaveProperty('KARAS_CHAT_SCRATCH_DIR')
    expect(env).not.toHaveProperty('KARAS_CHAT_VISUALS_DIR')
    expect(inheritedEnvToDelete).toEqual(
      expect.arrayContaining(['KARAS_CHAT_SCRATCH_DIR', 'KARAS_CHAT_VISUALS_DIR'])
    )
    if (supported) {
      expect(launch.options.plugins).toEqual([{ type: 'local', path: visuals!.skill!.pluginDir }])
      expect(launch.options.systemPrompt).toMatchObject({ append: 'Keep these instructions.' })
    } else {
      expect(launch.options.plugins).toBeUndefined()
      expect(launch.options.systemPrompt).toMatchObject({
        append: expect.stringMatching(
          /^Keep these instructions\.[\s\S]*```openui[\s\S]*karas-openui/
        )
      })
    }
  }
)

it('keeps look-around runs ephemeral in Claude without stripping tools and still resumes legacy transcripts', async () => {
  const root = mkdtempSync(join(tmpdir(), 'claude-look-around-'))
  roots.push(root)
  const accountHome = join(root, 'claude-home')
  const repo = join(root, 'repo')
  const savedSessionId = '11111111-1111-4111-8111-111111111111'
  const handle = claudeProviderHandle(savedSessionId, 'leaf-1')
  const resolve = async (readOnly: 'look-around' | null, hasSavedTranscript: boolean) => {
    const record = {
      ...agentSessionRecordFixture(),
      provider: 'claude',
      providerHandleChain: [
        { linkId: 'link-1', handle, origin: 'created' as const, mintedAtFence: 1, observedAt: 1 }
      ],
      accountHome: { variable: 'CLAUDE_CONFIG_DIR', path: accountHome }
    }
    return claudeStructuredLaunchPart({
      resolveLaunchArgs: () => [],
      resolveCommand: () => ({ command: '/usr/bin/claude', prefixArgs: [] }),
      resolveAuthPolicy: () => ({ account: 'system', env: {} }),
      hasTranscript: async () => hasSavedTranscript
    })(
      {
        record,
        launchDirectory: async () => repo,
        baseEnvironment: async () => ({}),
        launchEnv: () => ({}),
        environment: async () => ({}),
        visuals: async () => null,
        instructions: async () => null,
        toolServers: async () => SessionMcpTools.none,
        linkedSkills: async () => NO_LINKED_SKILLS,
        ownSkills: async () => [],
        linkedSkillsRefused: () => {},
        commandSettings: () => ({}),
        readOnly,
        toolFree: false
      },
      {
        sessionId: record.sessionId,
        workspaceId: record.location.workspaceId,
        hostId: record.location.executionHostId,
        agent: 'claude',
        providerHandle: handle
      }
    )
  }

  const ephemeralLook = await resolve('look-around', false)
  expect(ephemeralLook.launch.options.persistSession).toBe(false)
  expect(ephemeralLook.launch.options.tools).toBeUndefined()
  expect(ephemeralLook.launch.options.strictMcpConfig).toBeUndefined()
  expect(ephemeralLook.launch.resumesTranscript).toBe(false)
  expect(ephemeralLook.launch.options.resume).toBeUndefined()
  expect(ephemeralLook.launch.options.sessionId).toBe(savedSessionId)

  const legacyLook = await resolve('look-around', true)
  expect(legacyLook.launch.options.persistSession).toBe(false)
  expect(legacyLook.launch.resumesTranscript).toBe(true)
  expect(legacyLook.launch.options.resume).toBe(savedSessionId)

  const normal = await resolve(null, false)
  expect(normal.launch.options.persistSession).toBeUndefined()
  expect(normal.launch.resumesTranscript).toBe(true)
  expect(normal.launch.options.resume).toBe(savedSessionId)
})
