import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { TerminalCreateOptions } from '../runtime/terminal/launch/terminal-create-options'
import { makeTestBot } from './bot.test-fixture'
import type * as Home from './bot-home'
import { isHostShuttingDown } from '../startup/quit/host-shutdown-state'
import { BOT_HOME_START, type BotTerminalStart } from './bot-home-resume'
import {
  botTerminalState,
  closeBotTerminal,
  findBotTerminalCaller,
  findBotTerminalOwner,
  getBotTerminal,
  openBotTerminal,
  resumeBotTerminals
} from './bot-home-terminal'
import { terminalDirectory } from './bot-terminal-binding'
import { ensureBotHome } from './bot-home-surface'
import { botToolRelay } from './tool-relay/bot-tool-relay'

const profile = vi.hoisted(() => ({ path: '', attention: false, pause: vi.fn() }))
vi.mock('../persistence/loading-store/user-data-path', () => ({
  getCanonicalUserDataPath: () => profile.path
}))
vi.mock('./bot-home', async (original) => ({
  ...(await original<typeof Home>()),
  botsRootFolder: () => profile.path,
  botHomeFolder: (bot: { folder: string }) => join(profile.path, bot.folder)
}))
vi.mock('../startup/quit/host-shutdown-state', () => ({ isHostShuttingDown: vi.fn(() => false) }))
vi.mock('./bot-home-inbox-state', () => ({
  pauseBotHomeInbox: profile.pause,
  botHomeInboxNeedsAttention: () => profile.attention
}))

const fixture = () => {
  const bot = makeTestBot({
    agent: 'omp',
    surface: 'tui',
    generation: 2,
    launch: { model: 'provider/custom', options: { effort: 'high' } }
  })
  const workspace = { folderPath: join(profile.path, bot.folder), isUnread: false }
  const launch: TerminalCreateOptions = {}
  const state = {
    alive: false,
    incarnation: 'pty:1',
    handle: 'first',
    paneKey: '',
    token: '',
    launch,
    verdict: 'live',
    closed: false
  }
  let onExit: (() => void) | undefined
  const createTerminal = vi.fn(async (_selector: string, options: TerminalCreateOptions) => {
    options.onPtySpawnDispatched?.()
    options.onBeforeProviderSpawn?.()
    state.launch = options
    state.token = options.env!.KARAS_BOT_TOOLS_TOKEN
    state.paneKey = `${options.tabId}:${options.leafId}`
    state.alive = true
    return { handle: state.handle }
  })
  const closeTerminal = vi.fn(async () => {
    if (!state.closed) {
      return { ptyKilled: false, ptyStopVerdict: 'unverifiable' }
    }
    state.alive = false
    state.verdict = 'exited'
    return { ptyKilled: true }
  })
  const host = () =>
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: this host implements the terminal, bot and workspace operations used by the adapter. Inbox operations are isolated above.
    ({
      bots: { enabled: () => true, list: () => [bot], assertEnabled: vi.fn() },
      requireStore: () => ({
        getSettings: () => ({}),
        getRepos: () => [],
        getFolderWorkspace: () => workspace
      }),
      createTerminal,
      closeTerminal,
      getTerminalHandleForPaneKey: (pane: string) =>
        state.alive && pane === state.paneKey ? state.handle : null,
      getTerminalPtyIdForHandle: () => 'pty',
      getLiveTerminalPaneKey: (handle: string) =>
        state.alive && handle === state.handle ? state.paneKey : null,
      getTerminalProcessIncarnation: () => state.incarnation,
      getTerminalLaunchResult: () => ({ launchToken: state.launch.launchToken }),
      isPtyStopRequested: () => false,
      isLeafPtyProvenAbsent: () => Promise.resolve(false),
      getPtyLivenessVerdict: () => ({ status: state.verdict, cause: { kind: 'operator_close' } }),
      subscribeToPtyExit: (_id: string, listener: () => void) => {
        onExit = listener
        return () => {
          onExit = undefined
        }
      },
      getAgentStatusRowsForPane: () => [{ agentType: bot.agent, receivedAt: 500, state: 'working' }]
    }) as unknown as OrcaRuntimeService
  return { bot, workspace, state, createTerminal, closeTerminal, host, exit: () => onExit?.() }
}

beforeEach(async () => {
  profile.path = await mkdtemp(join(tmpdir(), 'bot-pty-'))
  profile.attention = false
  profile.pause.mockReset()
  const folder = join(profile.path, 'reviewer')
  await mkdir(folder)
  await writeFile(join(folder, 'bot.json'), JSON.stringify({ id: 'bot-1' }))
  await writeFile(join(folder, 'SOUL.md'), 'A quoted "soul".\n$(not a command)')
})

afterEach(async () => {
  botToolRelay.close()
  await rm(profile.path, { recursive: true, force: true })
})

it('binds a background agent once, preserves literal instructions and rejects the old process on replacement', async () => {
  const { bot, workspace, state, host, createTerminal } = fixture()
  const runtime = host()
  const first = await openBotTerminal(runtime, bot)
  const token = state.token
  expect(state.launch).toMatchObject({
    cwd: workspace.folderPath,
    presentation: 'background',
    launchAgent: 'omp'
  })
  const plan: BotTerminalStart = JSON.parse(state.launch.env![BOT_HOME_START])
  expect(plan.args).toEqual(
    expect.arrayContaining(['--model=provider/custom', '--thinking=high', 'always-ask'])
  )
  const prompt = await readFile(plan.args[plan.args.indexOf('--append-system-prompt') + 1], 'utf8')
  expect(prompt).toContain('A quoted "soul".\n$(not a command)')
  expect(prompt).toContain('karas bot inbox ack')
  expect(JSON.stringify(first)).not.toContain(token)
  expect(await readFile(join(terminalDirectory(bot.id), 'binding.json'), 'utf8')).not.toContain(
    token
  )
  expect(findBotTerminalCaller(runtime, token)).toEqual({
    botId: bot.id,
    handle: 'first',
    incarnation: 'pty:1',
    generation: 2
  })
  expect(findBotTerminalOwner(runtime, 'different')).toBeNull()
  expect(await openBotTerminal(runtime, bot)).toEqual(first)
  const restarted = host()
  state.handle = 'reminted'
  expect(await openBotTerminal(restarted, bot)).toEqual({ ...first, handle: 'reminted' })
  expect(createTerminal).toHaveBeenCalledTimes(1)
  state.incarnation = 'pty:2'
  expect(findBotTerminalCaller(restarted, token)).toBeNull()
  await expect(openBotTerminal(restarted, bot)).rejects.toThrow('bot_terminal_process_changed')
  expect(createTerminal).toHaveBeenCalledTimes(1)
})

it('keeps a switch fenced after an unverifiable stop, including across restarts', async () => {
  const { bot, state, host, createTerminal } = fixture()
  const runtime = host()
  await openBotTerminal(runtime, bot)
  await expect(closeBotTerminal(runtime, bot)).rejects.toThrow('bot_terminal_exit_unconfirmed')
  expect(botToolRelay.botOf(state.token)).toBeNull()
  const restarted = host()
  await expect(openBotTerminal(restarted, bot)).rejects.toThrow('bot_terminal_not_available')
  state.closed = true
  await closeBotTerminal(restarted, bot)
  const old = state.token
  const pane = state.paneKey
  state.incarnation = 'pty:2'
  const target = await openBotTerminal(restarted, bot)
  expect(target.paneKey).not.toBe(pane)
  expect(createTerminal).toHaveBeenCalledTimes(2)
  expect(findBotTerminalCaller(restarted, old)).toBeNull()
  expect(findBotTerminalCaller(restarted, state.token)?.incarnation).toBe('pty:2')
})

it('retains unread on background work and blocks grants immediately on user close', async () => {
  const { bot, state, exit, workspace, host } = fixture()
  const runtime = host()
  workspace.isUnread = true
  await openBotTerminal(runtime, bot)
  expect(botTerminalState(runtime, bot)).toMatchObject({
    phase: 'busy',
    unread: 1,
    lastActivityAt: 500
  })
  state.alive = false
  state.verdict = 'exited'
  exit()
  await vi.waitFor(() => expect(profile.pause).toHaveBeenCalledWith(runtime, bot.id))
  expect(getBotTerminal(runtime, bot)).toBeNull()
  expect(botToolRelay.botOf(state.token)).toBeNull()
  profile.attention = true
  expect(botTerminalState(runtime, bot)).toMatchObject({ phase: 'closed', needsYou: true })
  await vi.waitFor(async () => {
    await expect(readFile(join(terminalDirectory(bot.id), 'binding.json'))).rejects.toMatchObject({
      code: 'ENOENT'
    })
  })
})

it('rotates the grant when replacing a certified dead process and waits on uncertain liveness', async () => {
  const { bot, state, host, createTerminal } = fixture()
  const runtime = host()
  const target = await openBotTerminal(runtime, bot)
  const oldToken = state.token
  state.alive = false
  state.verdict = 'unverifiable'
  await expect(openBotTerminal(runtime, bot)).rejects.toThrow('bot_terminal_not_attached')
  expect(findBotTerminalCaller(runtime, oldToken)).toBeNull()
  state.verdict = 'exited'
  state.incarnation = 'pty:2'
  const restarted = await openBotTerminal(runtime, bot)
  expect(restarted).toMatchObject({ incarnation: 'pty:2', paneKey: target.paneKey })
  expect(createTerminal).toHaveBeenCalledTimes(3)
  expect(findBotTerminalCaller(runtime, oldToken)).toBeNull()
  expect(findBotTerminalCaller(runtime, state.token)?.incarnation).toBe('pty:2')
})

it.each(['shutdown', 'chat'] as const)(
  'cancels startup on %s during the binding read',
  async (reason) => {
    const { bot, host, createTerminal } = fixture()
    await openBotTerminal(host(), bot)
    const restarted = host()
    const resume = resumeBotTerminals(restarted, ensureBotHome)
    if (reason === 'shutdown') {
      vi.mocked(isHostShuttingDown).mockReturnValueOnce(true)
    } else {
      bot.surface = 'chat'
    }
    await resume
    expect(restarted.bots.assertEnabled).not.toHaveBeenCalled()
    expect(createTerminal).toHaveBeenCalledTimes(1)
    expect(getBotTerminal(restarted, bot)).toBeNull()
  }
)

it('passes literal Claude instructions as one argument and applies the selected permission', async () => {
  const { bot, state, host } = fixture()
  bot.agent = 'claude'
  bot.permissionMode = 'accept-edits'
  await openBotTerminal(host(), bot)
  const plan: BotTerminalStart = JSON.parse(state.launch.env![BOT_HOME_START])
  expect(plan.agent).toBe('claude')
  expect(plan.args.slice(0, 2)).toEqual(['--permission-mode', 'acceptEdits'])
  expect(plan.args[plan.args.indexOf('--append-system-prompt') + 1]).toContain(
    'A quoted "soul".\n$(not a command)'
  )
  expect(state.launch.command).toBeUndefined()
})

it('rejects a different home owner and unsupported permission before spawn', async () => {
  const { bot, workspace, host, createTerminal } = fixture()
  const runtime = host()
  bot.permissionMode = 'auto'
  await expect(openBotTerminal(runtime, bot)).rejects.toThrow('bot_terminal_permission_unsupported')
  await writeFile(join(workspace.folderPath, 'bot.json'), JSON.stringify({ id: 'another' }))
  await expect(openBotTerminal(runtime, bot)).rejects.toThrow('bot_folder_not_owned')
  expect(createTerminal).not.toHaveBeenCalled()
})
