import { randomBytes, randomUUID } from 'node:crypto'
import type { Bot } from '../../shared/bot-types'
import { BOT_TOOLS_TOKEN_ENV } from '../../shared/agent-session/lifecycle/launch/agent-session-caller-env'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { isHostShuttingDown } from '../startup/quit/host-shutdown-state'
import { botHomeFolder } from './bot-home'
import { admitBotHome, changeBotHome, isBotHomeSwitching } from './bot-home-guard'
import { isBotHomeMailComing, pauseBotHomeInbox } from './bot-home-inbox-state'
import { BOT_HOME_START, botHomeTab } from './bot-home-resume'
import {
  attached,
  forgetBinding,
  identify,
  readBinding,
  reclaim,
  type Bound,
  saveBinding,
  terminalDigest,
  terminalDirectory,
  target,
  type TerminalBinding
} from './bot-terminal-binding'
import { endBotTerminalTurns, watchBotTerminalTurns } from './bot-terminal-turns'
import { prepareBotTerminal } from './bot-tui-launch'
import { botToolRelay } from './tool-relay/bot-tool-relay'

type Runtime = OrcaRuntimeService
type Live = {
  binding: Bound
  revoke: () => void
  unsubscribe: () => void
  turns: ReturnType<typeof watchBotTerminalTurns>
}
const live = new WeakMap<Runtime, Map<string, Live>>()
const blocked = new WeakMap<Runtime, Set<string>>()

function current(runtime: Runtime, binding: TerminalBinding) {
  const bot = runtime.bots.list().find((entry) => entry.id === binding.botId)
  return (
    runtime.bots.enabled() &&
    bot?.surface === 'tui' &&
    !bot.paused &&
    !bot.shareViewer &&
    (bot.generation ?? 0) === binding.generation &&
    bot.agent === binding.agent &&
    !binding.closing &&
    !isBotHomeSwitching(bot.id)
  )
}

export function getBotTerminal(runtime: Runtime, bot: Bot) {
  const binding = live.get(runtime)?.get(bot.id)?.binding
  return binding &&
    binding.generation === (bot.generation ?? 0) &&
    current(runtime, binding) &&
    attached(runtime, binding)
    ? target(binding)
    : null
}

export function findBotTerminalOwner(runtime: Runtime, handle: string) {
  const homes = live.get(runtime)
  if (homes) {
    for (const { binding } of homes.values()) {
      if (binding.handle === handle && current(runtime, binding) && attached(runtime, binding)) {
        return {
          botId: binding.botId,
          generation: binding.generation,
          incarnation: binding.process.incarnation
        }
      }
    }
  }
  return null
}

export async function botTerminalMailComing(runtime: Runtime, handle: string): Promise<boolean> {
  const owner = findBotTerminalOwner(runtime, handle)
  return owner !== null && isBotHomeMailComing(runtime, owner.botId)
}

export function findBotTerminalCaller(runtime: Runtime, token: string | undefined) {
  const botId = token && botToolRelay.botOf(token)
  const binding = botId && live.get(runtime)?.get(botId)?.binding
  if (!binding || !token || binding.grantDigest !== terminalDigest(token)) {
    return null
  }
  const { handle, process } = binding
  return {
    botId: binding.botId,
    generation: binding.generation,
    handle,
    incarnation: process.incarnation
  }
}

function release(runtime: Runtime, botId: string) {
  const entry = live.get(runtime)?.get(botId)
  if (entry) {
    live.get(runtime)?.delete(botId)
    entry.unsubscribe()
    entry.revoke()
    entry.turns.stop()
  }
}

/** Mail that was still on its way to this Home no longer is, so a resting turn is decided again. */
export function recheckBotTerminalTurn(runtime: Runtime, botId: string) {
  live.get(runtime)?.get(botId)?.turns.ended()
}

function bind(runtime: Runtime, bot: Bot, binding: Bound) {
  const homes = live.get(runtime) ?? new Map<string, Live>()
  live.set(runtime, homes)
  release(runtime, bot.id)
  const revoke = botToolRelay.kept.bindTerminal(
    binding.grantDigest,
    bot.id,
    botHomeFolder(bot),
    () => current(runtime, binding) && attached(runtime, binding)
  )
  const { ptyId } = binding.process
  const unsubscribe = runtime.subscribeToPtyExit(ptyId, () => {
    if (homes.get(bot.id)?.binding !== binding) {
      return
    }
    release(runtime, bot.id)
    endBotTerminalTurns(runtime, bot.id, binding.handle, false)
    const verdict = runtime.getPtyLivenessVerdict(ptyId)
    if (
      verdict?.status === 'exited' &&
      (verdict.cause?.kind === 'operator_close' ||
        (verdict.cause?.kind === 'exited' && verdict.cause.exitCode === 0))
    ) {
      void changeBotHome(bot.id, () => retireClosedPane(runtime, bot, binding)).catch(() =>
        markBlocked(runtime, bot.id)
      )
    }
  })
  const home = target(binding)
  const turns = watchBotTerminalTurns(runtime, bot.id, home)
  homes.set(bot.id, { binding, revoke, unsubscribe, turns })
  blocked.get(runtime)?.delete(bot.id)
  return home
}

async function retireClosedPane(runtime: Runtime, bot: Bot, binding: Bound) {
  const saved = await readBinding(bot)
  if (saved?.launchDigest === binding.launchDigest && !live.get(runtime)?.has(bot.id)) {
    await pauseBotHomeInbox(runtime, bot.id)
    await forgetBinding(bot.id)
    endBotTerminalTurns(runtime, bot.id, binding.handle, true)
  }
}

export function botTerminalFailed(runtime: Runtime, botId: string): boolean {
  return blocked.get(runtime)?.has(botId) === true
}

function markBlocked(runtime: Runtime, botId: string) {
  const failed = blocked.get(runtime) ?? new Set<string>()
  failed.add(botId)
  blocked.set(runtime, failed)
}

export async function openBotTerminal(runtime: Runtime, bot: Bot) {
  if (bot.paused) {
    // The owner's own choice, not a Home that failed to open.
    throw new Error('bot_terminal_not_available')
  }
  const existing = getBotTerminal(runtime, bot)
  if (existing) {
    blocked.get(runtime)?.delete(bot.id)
    return existing
  }
  try {
    const previous = await readBinding(bot)
    if (previous) {
      if (!current(runtime, previous)) {
        throw new Error('bot_terminal_not_available')
      }
      const claimed = await reclaim(runtime, previous)
      if (claimed) {
        await saveBinding(claimed)
        if (!current(runtime, claimed) || !attached(runtime, claimed)) {
          throw new Error('bot_terminal_binding_changed')
        }
        return bind(runtime, bot, claimed)
      }
    }
    const { plan, worktreeId, env, text } = await prepareBotTerminal(
      runtime,
      bot,
      terminalDirectory(bot.id)
    )
    const launchToken = randomUUID()
    const token = randomBytes(32).toString('base64url')
    const leafId = previous?.leafId ?? randomUUID()
    const handle = runtime.createPreAllocatedTerminalHandle()
    const pending: TerminalBinding = {
      botId: bot.id,
      generation: bot.generation ?? 0,
      worktreeId,
      agent: plan.agent,
      leafId,
      handle,
      launchDigest: terminalDigest(launchToken),
      grantDigest: terminalDigest(token),
      promptDigest: terminalDigest(text)
    }
    const check = () => {
      if (isHostShuttingDown() || !current(runtime, pending)) {
        throw new Error('bot_terminal_not_available')
      }
    }
    check()
    await saveBinding(pending)
    const result = await runtime.createTerminal(`id:${worktreeId}`, {
      presentation: 'background',
      viewMode: 'terminal',
      title: bot.name,
      tabId: botHomeTab(leafId),
      leafId,
      preAllocatedHandle: handle,
      requireFreshPane: true,
      ...(previous ? { reopensPane: true } : {}),
      cwd: botHomeFolder(bot),
      launchAgent: plan.agent,
      launchToken,
      launchConfig: { agentCommand: plan.agent, agentArgs: '', agentEnv: {} },
      env: { ...env, [BOT_HOME_START]: JSON.stringify(plan), [BOT_TOOLS_TOKEN_ENV]: token },
      onBeforeProviderSpawn: check
    })
    const binding = identify(runtime, pending, result.handle)
    await saveBinding(binding)
    check()
    if (!attached(runtime, binding)) {
      throw new Error('bot_terminal_exited')
    }
    return bind(runtime, bot, binding)
  } catch (error) {
    markBlocked(runtime, bot.id)
    throw error
  }
}

export async function closeBotTerminal(runtime: Runtime, bot: Bot): Promise<void> {
  const saved = await readBinding(bot)
  if (!saved) {
    return
  }
  saved.closing = true
  await saveBinding(saved)
  release(runtime, bot.id)
  const binding = await reclaim(runtime, saved)
  if (binding) {
    const { ptyId } = binding.process
    const result = await runtime.closeTerminal(binding.handle)
    if (
      result.ptyStopVerdict ||
      (!result.ptyKilled && runtime.getPtyLivenessVerdict(ptyId)?.status !== 'exited')
    ) {
      throw new Error('bot_terminal_exit_unconfirmed')
    }
  }
  await forgetBinding(bot.id)
  blocked.get(runtime)?.delete(bot.id)
  endBotTerminalTurns(runtime, bot.id, saved.handle, true)
}

export async function resumeBotTerminals(
  runtime: Runtime,
  openHome: (runtime: Runtime, botId: string) => Promise<unknown>,
  /** Finishes a switch the host stopped in: mail still in a Chat would never open this Home. */
  takeOverMail: (runtime: Runtime, bot: Bot) => Promise<void>
): Promise<void> {
  if (!runtime.bots.enabled()) {
    return
  }
  for (const bot of runtime.bots.list()) {
    if (isHostShuttingDown()) {
      return
    }
    if (bot.surface !== 'tui' || bot.paused || bot.shareViewer) {
      continue
    }
    try {
      await admitBotHome(bot.id, async () => {
        await takeOverMail(runtime, bot)
        const saved = await readBinding(bot)
        if (saved && !isHostShuttingDown() && current(runtime, saved)) {
          await openHome(runtime, bot.id)
        }
      })
    } catch {
      markBlocked(runtime, bot.id)
    }
  }
}
