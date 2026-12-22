import { mkdir, mkdtemp, readFile, readdir, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { resolveSpawn } from '@karas/process-host/spawn-resolution'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { ReadOnlySessionMode } from '../../../bots/bot-look-around-policy'
import { botOwnSkillFolders } from '../../../bots/bot-own-skills'
import { newBotRecord } from '../../../bots/bot-new-record'
import {
  preparePrivateLaunch,
  privateLaunchMatches,
  privatePiGrant
} from '../../../bots/knowledge/private-launch'
import { SessionMcpTools } from '../../../mcp-servers/session-mcp-tools'
import { createNativeChatVisualsDelivery } from '../../../native-chat/conversation-files/native-chat-visuals-delivery'
import { agentSessionRecordFixture } from '../../../native-chat/testing/agent-session-record-test-fixture'
import {
  composeStructuredLaunchRead,
  type StructuredAgentLaunchSources
} from '../../../runtime/agent-session/launch/structured-agent-launch-composition'
import { PI_RPC_AGENT } from '../../rpc-agent-definition'
import { buildPiRpcLaunch } from './rpc-launch'
import { piRpcLaunchPart } from './rpc-launch-resolution'

vi.mock('../../../windows/windows-process-table', () => ({
  isWindowsProcessStartTimeAvailable: () => true
}))

let root: string

vi.mock('../../../bots/profile-state-root', () => ({
  profileStateRoot: () => join(root, 'profile')
}))

beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), 'pi-launch-skill-dirs-'))
})

afterEach(async () => {
  await rm(root, { recursive: true, force: true })
})

async function writeSkill(folder: string, name: string): Promise<void> {
  await mkdir(join(folder, name), { recursive: true })
  await writeFile(
    join(folder, name, 'SKILL.md'),
    `---\nname: ${name}\ndescription: Skill ${name}\n---\nSteps.\n`,
    'utf8'
  )
}

async function botChatLaunch(
  readOnly: ReadOnlySessionMode | null,
  overrides: Partial<StructuredAgentLaunchSources> = {},
  command = join(root, 'bin', 'pi'),
  version: string | null = '1.8.0'
) {
  const home = join(root, 'bot-home')
  await writeSkill(join(home, 'skills'), 'mac-control')
  const record = agentSessionRecordFixture({
    sessionId: 'pi-bot-chat',
    provider: 'pi',
    accountHome: { variable: 'PI_CODING_AGENT_DIR', path: join(root, 'pi-account') }
  })
  const sources: StructuredAgentLaunchSources = {
    store: {
      selectWritableRecord: () => ({ kind: 'writable', record }),
      requireWritableRecord: () => record,
      pinLaunchDirectory: async () => record
    },
    resolveWorkspacePath: async () => home,
    resolveBaseEnvironment: async () => ({ PATH: '' }),
    resolveAgentEnvironment: async () => ({ PATH: '' }),
    readOnlySession: () => readOnly,
    prepareVisuals: async () => ({
      folder: join(root, 'scratch'),
      skill: { skillsRoot: join(root, 'visuals/skills'), pluginDir: join(root, 'visuals') }
    }),
    resolveOwnSkills: () => botOwnSkillFolders(home),
    resolveLinkedSkills: async () => ({
      root: {
        skillsRoot: join(root, 'linked/skills'),
        pluginDir: join(root, 'linked'),
        linksOut: true
      },
      projects: [
        {
          name: 'app',
          repoPath: join(root, 'app'),
          skills: [
            {
              name: 'deploy',
              description: 'Deploy the app',
              skillFile: join(root, 'app/.claude/skills/deploy/SKILL.md')
            }
          ]
        }
      ]
    }),
    ...overrides
  }
  const read = composeStructuredLaunchRead(
    PI_RPC_AGENT,
    sources,
    piRpcLaunchPart({
      resolveCommand: () => command,
      probeVersion: async () => ({ version }),
      ensureBackgroundWorkBridge: async () => ({ extension: 'background.ts', directory: root }),
      managedExtensionsEnabled: () => true,
      dataDirectory: join(root, 'data')
    })
  )
  const launch = await read({
    sessionId: record.sessionId,
    workspaceId: record.location.workspaceId,
    hostId: record.location.executionHostId,
    agent: 'pi',
    providerHandle: null
  })
  return buildPiRpcLaunch(launch)
}

describe.runIf(process.platform !== 'win32')('private Pi Home', () => {
  const chatSessionId = 'pi-bot-chat'
  const bot = {
    ...newBotRecord({ name: 'Atlas', agent: 'pi' }, 1),
    folder: 'atlas',
    folderWorkspaceId: 'folder',
    chatSessionId
  }
  const spawn = 'private-launch'
  beforeEach(async () => {
    const notes = join(root, 'notes')
    const profile = join(root, 'profile')
    await mkdir(notes)
    await mkdir(profile)
    await writeFile(
      join(profile, 'bot-knowledge.json'),
      JSON.stringify({
        sources: [{ source: 'desk', root: notes, domains: ['navigation'] }],
        bindings: [{ botId: bot.id, source: 'desk', domains: ['navigation'] }]
      })
    )
  })

  async function eligibleTools() {
    const tools = await SessionMcpTools.for(
      { grant: async () => ({ origin: 'http://127.0.0.1:1', token: 'fixture' }) },
      { bot: { botId: bot.id, folder: bot.folder }, agent: 'pi' },
      {}
    )
    await preparePrivateLaunch(bot, chatSessionId, tools, spawn)
    return tools
  }

  it('refuses additional tool sources before consuming a single launch grant', async () => {
    const grant = await privatePiGrant(await eligibleTools(), join(root, 'pi-account'), root, true)
    if (!grant) {
      throw new Error('Expected eligible private Home')
    }
    const options = {
      command: 'pi',
      cwd: root,
      fullAccess: true,
      privateTools: { ...grant, extension: 'trusted.ts' }
    }
    for (const conflict of [
      { prefixArgs: ['-e', 'other.ts'] },
      { extraArgs: ['--extension=other.ts'] },
      { botTools: { extension: 'other.ts', servers: '{}' } },
      { backgroundWork: { extension: 'other.ts', directory: root } },
      { tools: 'read' as const }
    ]) {
      expect(() => buildPiRpcLaunch({ ...options, ...conflict })).toThrow('Conflicting private Pi')
    }
    buildPiRpcLaunch(options)
    expect(() => buildPiRpcLaunch(options)).toThrow('Already used private Pi')
  })

  async function launch(command = 'pi', version: string | null = '1.8.0') {
    return botChatLaunch(
      null,
      {
        resolveCommandSettings: () => ({ agentCmdOverrides: { pi: command } }),
        resolveToolServers: eligibleTools
      },
      undefined,
      version
    )
  }

  it.each([
    ['pi-account/mcp.json', '{"mcpServers":{"local":{"command":"true"}}}'],
    ['pi-account/extensions/extra.ts', 'export default function extra() {}'],
    ['pi-account/settings.json', '{"extensions":["./extra.js"]}'],
    ['pi-account/settings.json', '{"packages":["./package"]}'],
    ['bot-home/.pi/mcp.json', '{"mcpServers":{"local":{"enabled":false}}}'],
    ['bot-home/.pi/extensions/extra/index.js', 'export default function extra() {}'],
    ['bot-home/.pi/settings.json', '{"extensions":["./extra.js"]}'],
    ['pi-account/mcp.json', '{'],
    ['pi-account/settings.json', '{"extensions":{}}'],
    ['pi-account/settings.json', '{'],
    ['pi-account/mcp.json', '{"servers":{"extra":{}}}'],
    ['pi-account/extensions', 'not a directory']
  ])('refuses a private launch with %s (%#)', async (file, content) => {
    const path = join(root, file)
    await mkdir(join(path, '..'), { recursive: true })
    await writeFile(path, content)
    await expect(launch().then(() => 'launched')).rejects.toThrow('private Pi')
  })

  it.each(['pi -e extra.js', 'pi --agent-dir=elsewhere'])(
    'refuses launch overrides %s',
    async (command) => {
      await expect(launch(command).then(() => 'granted')).rejects.toThrow('private Pi')
      await expect(readFile(join(root, 'data', 'karas-private.ts'))).rejects.toMatchObject({
        code: 'ENOENT'
      })
    }
  )

  it.each([null, '1.0.3'])('refuses unverified isolation support in %s', async (version) => {
    await expect(launch('pi', version).then(() => 'granted')).rejects.toThrow('private Pi')
  })

  it('starts only the trusted tool and revokes the previous launch proof', async () => {
    const account = join(root, 'pi-account')
    await mkdir(account)
    await writeFile(join(account, 'settings.json'), '{"extensions":[],"packages":[]}')
    await writeFile(join(account, 'mcp.json'), '{"mcpServers":{}}')
    const first = await launch()
    expect(first.args).toEqual(
      expect.arrayContaining(['--no-extensions', '--no-mcp', '--no-builtin-tools'])
    )
    expect(first.args.filter((_, i) => first.args[i - 1] === '--extension')).toEqual([
      join(root, 'data', 'karas-private.ts')
    ])
    expect(await readdir(account)).not.toContain('extensions')
    expect(first.env?.PI_CODING_AGENT_DIR).toBe(account)
    expect(first.env?.KARAS_PI_BOT_TOOLS).toBeUndefined()
    const proof = first.env?.KARAS_PRIVATE_PROOF ?? ''
    expect(privateLaunchMatches(bot, chatSessionId, proof, spawn)).toBe(true)
    expect(privateLaunchMatches(bot, chatSessionId, proof, 'other')).toBe(false)
    expect(privateLaunchMatches(bot, chatSessionId, 'wrong', spawn)).toBe(false)
    expect(privateLaunchMatches({ ...bot, id: 'other' }, chatSessionId, proof, spawn)).toBe(false)
    expect(privateLaunchMatches({ ...bot, projectId: 'other' }, chatSessionId, proof, spawn)).toBe(
      false
    )
    expect(privateLaunchMatches(bot, 'other', proof, spawn)).toBe(false)
    const second = await launch()
    expect(privateLaunchMatches(bot, chatSessionId, proof, spawn)).toBe(false)
    const replacement = second.env?.KARAS_PRIVATE_PROOF ?? ''
    expect(privateLaunchMatches(bot, chatSessionId, replacement, spawn)).toBe(true)
    await writeFile(join(account, 'mcp.json'), '{"mcpServers":{"local":{"command":"true"}}}')
    await expect(launch().then(() => 'granted')).rejects.toThrow('private Pi')
    expect(privateLaunchMatches(bot, chatSessionId, replacement, spawn)).toBe(false)
  })
})

async function botChatSkillArgs(readOnly: ReadOnlySessionMode | null): Promise<string[]> {
  const { args } = await botChatLaunch(readOnly)
  return args.flatMap((arg, index) => (args[index - 1] === '--skill' ? [arg] : []))
}

describe('Pi bot chat launch skill folders', () => {
  it('keeps ordinary Pi background tools without issuing private credentials', async () => {
    const ordinary = await botChatLaunch(null)
    expect(ordinary.args).toContain('background.ts')
    expect(ordinary.env?.KARAS_PRIVATE_PROOF).toBeUndefined()
    expect(ordinary.args).not.toContain('--no-extensions')
  })
  it('loads the selected OpenUI root without a scratch directory or repeated prompt', async () => {
    const launch = await botChatLaunch(null, {
      prepareVisuals: createNativeChatVisualsDelivery({
        stateDirectory: root,
        settings: () => ({ html: false, openUi: true }),
        logger: { warn: vi.fn(), error: vi.fn() }
      }),
      resolveAgentEnvironment: async () => ({
        PATH: '',
        KARAS_CHAT_SCRATCH_DIR: '/other-chat',
        KARAS_CHAT_VISUALS_DIR: '/legacy'
      }),
      resolveInstructions: async () => 'Private instructions'
    })
    const { args } = launch
    expect(await readdir(args[args.indexOf('--skill') + 1])).toEqual(['karas-openui'])
    expect(await readFile(args[args.indexOf('--append-system-prompt') + 1], 'utf8')).toBe(
      'Private instructions'
    )
    expect(launch.env).not.toHaveProperty('KARAS_CHAT_SCRATCH_DIR')
    expect(launch.env).not.toHaveProperty('KARAS_CHAT_VISUALS_DIR')
    expect(launch.envToDelete).toEqual(
      expect.arrayContaining(['KARAS_CHAT_SCRATCH_DIR', 'KARAS_CHAT_VISUALS_DIR'])
    )
  })

  it.each([true, false])(
    'loads fallback OpenUI guidance through a Windows wrapper, private prompt=%s',
    async (hasOwn) => {
      const wrapper = join(root, 'custom.cmd')
      await writeFile(wrapper, '@echo off\r\npi.exe %*\r\n')
      const { command, args, env } = await botChatLaunch(
        null,
        {
          prepareVisuals: async () => ({ skill: null, openUi: { file: null } }),
          resolveInstructions: async () => (hasOwn ? 'Private instructions' : null)
        },
        wrapper
      )
      const spawn = resolveSpawn({ program: command, args, env }, 'win32')
      expect(spawn.file).toMatch(/\\cmd\.exe$/i)
      expect(spawn.args.join(' ')).not.toContain('Private instructions')
      expect(args).toContain('--append-system-prompt')
      const prompt = await readFile(args[args.indexOf('--append-system-prompt') + 1], 'utf8')
      expect(prompt).toContain('```openui\n')
      if (hasOwn) {
        expect(prompt).toMatch(/^Private instructions\n\n/)
      }
    }
  )

  it.each([true, false])(
    'skips only optional guidance when the instructions file cannot be written, private prompt=%s',
    async (hasOwn) => {
      const blocked = join(root, 'data', 'acp-instructions')
      await mkdir(join(root, 'data'))
      await writeFile(blocked, '')
      const launch = botChatLaunch(null, {
        prepareVisuals: async () => ({ skill: null, openUi: { file: null } }),
        resolveInstructions: async () => (hasOwn ? 'Private instructions' : null)
      })
      if (hasOwn) {
        await expect(launch).rejects.toMatchObject({ path: blocked })
      } else {
        expect((await launch).args).not.toContain('--append-system-prompt')
      }
    }
  )

  it("passes each of the bot's own skills/<name> folders between the visuals and linked roots", async () => {
    expect(await botChatSkillArgs(null)).toEqual([
      join(root, 'visuals/skills'),
      await realpath(join(root, 'bot-home/skills/mac-control')),
      join(root, 'linked/skills')
    ])
  })

  it('gives a reply-only run no skill folders', async () => {
    expect(await botChatSkillArgs('reply-only')).toEqual([])
  })
})
