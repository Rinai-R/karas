// This module also runs in the PTY daemon. Keep it independent of Electron and the Bot store.
import { lstat, realpath } from 'node:fs/promises'
import { basename, dirname, isAbsolute } from 'node:path'
import { programLaunch } from '../daemon/program-resume/launch'
import type { ProgramSession } from '../daemon/program-resume/session'

export const BOT_HOME_START = 'KARAS_BOT_HOME_START'

export type BotTerminalStart = {
  agent: 'omp' | 'claude'
  cwd: string
  args: string[]
  freshId: string
  sessions: string
}

export function botHomeTab(leafId: string): string {
  return `bot-home-${leafId}`
}

const UUID = /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i

async function existingPath(path: string) {
  try {
    return await realpath(path)
  } catch (error) {
    if (error instanceof Error && 'code' in error && error.code === 'ENOENT') {
      return null
    }
    throw error
  }
}

// Only the session selector comes from the authenticated report. Never replay a command, flags,
// permissions or an old prompt from the pane. An initial omp report may have no --restore yet.
async function sessionArgs(saved: ProgramSession['saved'], plan: BotTerminalStart) {
  if (!saved || (saved.cwd !== plan.cwd && (await existingPath(saved.cwd)) !== plan.cwd)) {
    return null
  }
  const [command, flag, id] = saved.argv
  if (basename(command).replace(/\.exe$/i, '') !== plan.agent || !id) {
    return null
  }
  if (plan.agent === 'claude') {
    return flag === '--resume' && UUID.test(id) ? [flag, id] : null
  }
  if (
    flag !== '--restore' ||
    !isAbsolute(id) ||
    !id.endsWith('.jsonl') ||
    (dirname(id) !== plan.sessions &&
      (await existingPath(dirname(id))) !== (await realpath(plan.sessions)))
  ) {
    return null
  }
  const file = await lstat(id).catch((error: NodeJS.ErrnoException) => {
    if (error.code === 'ENOENT') {
      return null
    }
    throw error
  })
  return file?.isFile() ? [flag, id] : null
}

/** Ordinary terminals retain the daemon's normal shell fallback. A Bot PTY ends with its agent. */
export async function terminalProgramLaunch(
  session: ProgramSession,
  shell: string,
  env: Record<string, string>,
  explicit: boolean
) {
  const pane = env.KARAS_PANE_KEY
  const leaf = pane?.split(':')[1]
  const encoded = env[BOT_HOME_START]
  delete env[BOT_HOME_START]
  if (!leaf || pane !== `${botHomeTab(leaf)}:${leaf}`) {
    if (encoded) {
      throw new Error('bot_terminal_pane_mismatch')
    }
    return { direct: false, resume: await programLaunch(session, shell, env, explicit) }
  }
  // A layout restore can attach the live pane, but only the current Bot owner can start it.
  if (!encoded || !env.KARAS_AGENT_LAUNCH_TOKEN || !env.KARAS_BOT_TOOLS_TOKEN) {
    throw new Error('bot_terminal_owner_required')
  }
  const plan: BotTerminalStart = JSON.parse(encoded)
  if ((plan.agent !== 'omp' && plan.agent !== 'claude') || !UUID.test(plan.freshId)) {
    throw new Error('bot_terminal_launch_invalid')
  }
  const previous = await sessionArgs(session.saved, plan)
  if (!previous && session.saved) {
    session.shellReturned()
  }
  const selector = previous ?? ['--session-id', plan.freshId]
  const argv = [plan.agent, ...selector, ...plan.args]
  const resume = await programLaunch(
    { ...session, saved: { argv, cwd: plan.cwd } },
    shell,
    env,
    false,
    true
  )
  if (!resume || resume.failed) {
    throw new Error('bot_terminal_agent_unavailable')
  }
  return { direct: true, resume }
}
