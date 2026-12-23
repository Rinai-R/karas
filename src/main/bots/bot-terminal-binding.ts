import { createHash, randomUUID } from 'node:crypto'
import { mkdir, readFile, rename, rm, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { z } from 'zod'
import { lazyZodSchema } from '../../shared/schema/lazy-zod-schema'
import type { Bot } from '../../shared/bot-types'
import { makePaneKey } from '../../shared/workspace-layout/stable-pane-id'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { botHomeTab } from './bot-home-resume'
import { folderWorkspaceKey } from '../../shared/workspace/identity/workspace-scope'
import { getCanonicalUserDataPath } from '../persistence/loading-store/user-data-path'

const binding = lazyZodSchema(() => {
  const digest = z.string().regex(/^[0-9a-f]{64}$/)
  return z.object({
    botId: z.string(),
    generation: z.number().int().nonnegative(),
    worktreeId: z.string(),
    agent: z.enum(['omp', 'claude']),
    leafId: z.uuid(),
    /** Chosen before the spawn and exported to the process, which can prove itself with no other. */
    handle: z.string(),
    launchDigest: digest,
    promptDigest: digest,
    grantDigest: digest,
    process: z.object({ ptyId: z.string(), incarnation: z.string() }).optional(),
    closing: z.boolean().optional()
  })
})

export type TerminalBinding = z.infer<typeof binding>
export type Bound = TerminalBinding & { process: NonNullable<TerminalBinding['process']> }

function paneOf(saved: TerminalBinding) {
  return makePaneKey(botHomeTab(saved.leafId), saved.leafId)
}

export function target(binding: Bound) {
  const {
    worktreeId,
    generation,
    handle,
    process: { incarnation }
  } = binding
  return {
    surface: 'tui' as const,
    worktreeId,
    paneKey: paneOf(binding),
    handle,
    incarnation,
    generation
  }
}

export function attached(runtime: OrcaRuntimeService, saved: Bound) {
  const { handle } = saved
  const { incarnation, ptyId } = saved.process
  return (
    runtime.getLiveTerminalPaneKey(handle) === paneOf(saved) &&
    runtime.getTerminalPtyIdForHandle(handle) === ptyId &&
    runtime.getTerminalProcessIncarnation(handle) === incarnation &&
    !runtime.isPtyStopRequested(ptyId)
  )
}

export function identify(
  runtime: OrcaRuntimeService,
  saved: TerminalBinding,
  handle: string
): Bound {
  const ptyId = runtime.getTerminalPtyIdForHandle(handle)
  const incarnation = runtime.getTerminalProcessIncarnation(handle)
  if (!ptyId || !incarnation || runtime.getLiveTerminalPaneKey(handle) !== paneOf(saved)) {
    throw new Error('bot_terminal_identity_missing')
  }
  if (saved.process) {
    if (saved.process.ptyId !== ptyId || saved.process.incarnation !== incarnation) {
      throw new Error('bot_terminal_process_changed')
    }
  } else {
    const launch = runtime.getTerminalLaunchResult(ptyId)
    if (!launch?.launchToken || terminalDigest(launch.launchToken) !== saved.launchDigest) {
      throw new Error('bot_terminal_launch_changed')
    }
  }
  if (handle !== saved.handle) {
    // A window can attach the surviving process first, under a handle its environment never had.
    runtime.registerPreAllocatedHandleForPty(ptyId, saved.handle)
    if (runtime.getLiveTerminalPaneKey(saved.handle) !== paneOf(saved)) {
      throw new Error('bot_terminal_identity_missing')
    }
  }
  return { ...saved, process: { ptyId, incarnation } }
}

/** Probe the same stable pane on a new host graph. The admission hook prevents this lookup from
 * creating a shell or another writer, including when the saved binding predates spawn completion. */
export async function reclaim(
  runtime: OrcaRuntimeService,
  saved: TerminalBinding
): Promise<Bound | null> {
  const paneKey = paneOf(saved)
  const handle = runtime.getTerminalHandleForPaneKey(paneKey)
  if (handle && runtime.getLiveTerminalPaneKey(handle) === paneKey) {
    return identify(runtime, saved, handle)
  }
  const previous = saved.process
  if (previous) {
    const verdict = runtime.getPtyLivenessVerdict(previous.ptyId)
    if (verdict?.status === 'exited' || (await runtime.isLeafPtyProvenAbsent(previous.ptyId))) {
      return null
    }
  }
  const absent = new Error('bot_terminal_not_attached')
  try {
    const result = await runtime.createTerminal(`id:${saved.worktreeId}`, {
      presentation: 'background',
      tabId: botHomeTab(saved.leafId),
      leafId: saved.leafId,
      preAllocatedHandle: saved.handle,
      reopensPane: true,
      onPtySpawnDispatched() {
        throw absent
      }
    })
    return identify(runtime, saved, result.handle)
  } catch (error) {
    if (error === absent && !previous) {
      return null
    }
    throw error
  }
}

export function terminalDigest(value: string) {
  return createHash('sha256').update(value).digest('hex')
}

export function terminalDirectory(botId: string) {
  return join(getCanonicalUserDataPath(), 'bot-home-terminals', terminalDigest(botId))
}

/** Only removal of the Bot itself retires its private transcripts. */
export async function deleteBotTerminalData(botId: string): Promise<void> {
  await rm(terminalDirectory(botId), { recursive: true, force: true })
}

export async function writePrivateFile(path: string, text: string) {
  await mkdir(dirname(path), { recursive: true, mode: 0o700 })
  const temp = `${path}.${randomUUID()}`
  try {
    await writeFile(temp, text, { flag: 'wx', mode: 0o600, flush: true })
    await rename(temp, path)
  } finally {
    await rm(temp, { force: true })
  }
}

function bindingPath(botId: string) {
  return join(terminalDirectory(botId), 'binding.json')
}

export async function readBinding(bot: Bot): Promise<TerminalBinding | null> {
  const text = await readFile(bindingPath(bot.id), 'utf8').catch((error: NodeJS.ErrnoException) => {
    if (error.code === 'ENOENT') {
      return null
    }
    throw error
  })
  if (text === null) {
    return null
  }
  const saved = binding.parse(JSON.parse(text))
  if (
    saved.botId !== bot.id ||
    saved.generation !== (bot.generation ?? 0) ||
    saved.worktreeId !== folderWorkspaceKey(bot.folderWorkspaceId) ||
    saved.agent !== bot.agent
  ) {
    throw new Error('bot_terminal_binding_conflict')
  }
  return saved
}

export function saveBinding(saved: TerminalBinding) {
  return writePrivateFile(bindingPath(saved.botId), JSON.stringify(saved))
}

export async function forgetBinding(botId: string) {
  await rm(bindingPath(botId), { force: true })
  await rm(join(terminalDirectory(botId), 'instructions'), { force: true })
}
