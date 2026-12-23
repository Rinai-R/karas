import type { PtyCreationDisposition } from '../../../shared/terminal/pty/lifecycle/pty-creation-disposition'
import { TerminalCreationWork } from '../terminal-host/terminal-creation-work'
import type { SubprocessHandle } from '../sessions/session-subprocess-handle'
import { normalizePtySize } from '../protocol/daemon-pty-size'
import { TerminalAttachCanceledError } from '../protocol/daemon-errors'
import { createDaemonPtyEnvironment } from './spawn-environment'
import { openProgramSession } from '../program-resume/session'
import { terminalProgramLaunch } from '../../bots/bot-home-resume'
import { createPtyShellLaunchPlan } from './shell-launch-plan'
import { spawnNativeDaemonPty, type SpawnedDaemonPty } from './native-pty-spawn'
import {
  formatPtySpawnError,
  preflightPtySpawn,
  preflightPtySpawnHealth,
  runPtySpawnHealthProbe
} from './spawn-preflight'
import { createDaemonPtySubprocessHandle } from './subprocess-handle'
import { windowsAttemptStartupCommand } from '../../providers/shell-launch/windows/shell-fallback-chain'
import { noteTerminalRuntimeReleaseUser } from '../../node-runtime/managed-runtime-release-users'
import type { StartupCommandDelivery } from '../../../shared/agent-launch/startup/codex-startup-delivery'
import type { TuiAgent } from '../../../shared/agent-launch/catalog/tui-agent'

const PTY_SPAWN_HEALTH_RETRY_ATTEMPTS = 2

export type PtySubprocessOptions = {
  sessionId: string
  cols: number
  rows: number
  cwd?: string
  env?: Record<string, string>
  envToDelete?: string[]
  command?: string
  startupCommandDelivery?: StartupCommandDelivery
  launchAgent?: TuiAgent
  shellOverride?: string
  /** Unix interactive profile args are ignored for command and agent launches. */
  terminalShellArgs?: string[]
  terminalWindowsWslDistro?: string | null
  terminalWindowsPowerShellImplementation?: 'auto' | 'powershell.exe' | 'pwsh.exe'
  onCreationDisposition?: (disposition: PtyCreationDisposition) => void
  assertCreateAllowed?: () => void
  isCanceled?: () => boolean
  /** Aborts in-progress cwd validation; `isCanceled` is only polled between steps. */
  cancelSignal?: AbortSignal
  onMacosTccSpawnStrategy?: (strategy: 'wrapped' | 'direct') => void
}

export async function checkPtySpawnHealth(): Promise<void> {
  if (!(await preflightPtySpawnHealth())) {
    return
  }
  let lastError: unknown
  for (let attempt = 1; attempt <= PTY_SPAWN_HEALTH_RETRY_ATTEMPTS; attempt++) {
    try {
      await runPtySpawnHealthProbe()
      return
    } catch (error) {
      lastError = error
      if (attempt < PTY_SPAWN_HEALTH_RETRY_ATTEMPTS) {
        console.warn(
          `[daemon] PTY spawn health probe attempt ${attempt} failed; retrying`,
          error instanceof Error ? error.message : error
        )
      }
    }
  }
  throw lastError instanceof Error ? lastError : new Error(String(lastError))
}

/** Plan first so validation uses the host or WSL cwd that spawn will actually use. */
export async function createPtySubprocess(opts: PtySubprocessOptions): Promise<SubprocessHandle> {
  const work = new TerminalCreationWork()
  try {
    const size = normalizePtySize(opts.cols, opts.rows)
    const env = createDaemonPtyEnvironment(opts)
    const launch = createPtyShellLaunchPlan(opts, env)

    await preflightPtySpawn({
      validationCwd: launch.validationCwd,
      cwdWasExplicit: opts.cwd !== undefined,
      sessionId: opts.sessionId,
      ...(opts.cancelSignal ? { signal: opts.cancelSignal } : {})
    })
    if (opts.isCanceled?.()) {
      throw new TerminalAttachCanceledError(opts.sessionId)
    }

    const program = await openProgramSession(opts.sessionId, env)
    const { resume, direct } = await terminalProgramLaunch(
      program,
      launch.shellPath,
      env,
      Boolean(opts.command || opts.launchAgent)
    )
    let failed = resume?.failed
    const start = (restore: boolean) =>
      spawnNativeDaemonPty({
        creationWork: work,
        assertCreateAllowed: opts.assertCreateAllowed,
        shellPath: restore && resume && !resume.failed ? resume.shellPath : launch.shellPath,
        shellArgs: restore && resume && !resume.failed ? resume.shellArgs : launch.shellArgs,
        spawnCwd: restore && resume && !resume.failed ? resume.cwd : launch.spawnCwd,
        env,
        cols: size.cols,
        rows: size.rows,
        windowsFallbackAttempts: restore ? [] : launch.windowsFallbackAttempts,
        // User-configured shell args can carry a command (`pwsh -Command ...`); never respawn those.
        primaryArgsRespawnSafe:
          !restore && !launch.startupCommandDeliveredInShellArgs && !opts.terminalShellArgs?.length,
        onMacosTccSpawnStrategy: opts.onMacosTccSpawnStrategy,
        ...(opts.cancelSignal ? { signal: opts.cancelSignal } : {})
      })
    let spawned: SpawnedDaemonPty
    try {
      if (resume && !failed) {
        try {
          spawned = await start(true)
        } catch (error) {
          if (direct || opts.cancelSignal?.aborted || opts.isCanceled?.()) {
            throw error
          }
          program.shellReturned()
          failed = true
          spawned = await start(false)
        }
      } else {
        spawned = await start(false)
      }
    } catch (error) {
      // A cancel that lands while ConPTY's startup is awaited is a cancel, not a spawn failure.
      if (opts.cancelSignal?.aborted) {
        throw new TerminalAttachCanceledError(opts.sessionId)
      }
      if (process.platform === 'win32') {
        throw formatPtySpawnError(error, launch.shellPath, launch.spawnCwd)
      }
      throw error
    }

    // Recorded here too: the shell outlives an app that quits before writing its own record.
    noteTerminalRuntimeReleaseUser(
      env,
      [spawned.shellPath, ...launch.shellArgs],
      spawned.process.pid
    )
    const handle = createDaemonPtySubprocessHandle({
      process: spawned.process,
      program,
      resumeFailed: failed,
      physicalOwner: spawned.physicalOwner,
      shellPath:
        resume && !failed && process.platform !== 'win32' ? launch.shellPath : spawned.shellPath,
      spawnCwd: spawned.spawnCwd,
      env,
      startupCommandDeliveredInShellArgs:
        spawned.startupCommandDeliveredInShellArgs ?? launch.startupCommandDeliveredInShellArgs,
      reportsChildExitStatus: spawned.reportsChildExitStatus,
      requestedCwd: opts.cwd,
      sessionId: opts.sessionId,
      startupAgentRecognition: launch.startupAgentRecognition,
      // Claimed here, synchronously with the handle's own subscription, so no event falls between.
      ...(spawned.claimStartupEvents ? { startupEvents: spawned.claimStartupEvents() } : {})
    })
    const startupCommand = windowsAttemptStartupCommand(
      launch.windowsFallbackAttempts,
      spawned.shellPath
    )
    return startupCommand === undefined ? handle : { ...handle, startupCommand }
  } finally {
    await work.finish()
    opts.onCreationDisposition?.(await work.completion)
  }
}
