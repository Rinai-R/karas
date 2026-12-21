import { spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync, readFileSync, rmSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'

export const DEV_RELAUNCH_REQUEST_PATH_ENV = 'KARAS_DEV_RELAUNCH_REQUEST_PATH'

export function createDevRelaunchRequestPath(
  pid = process.pid,
  suffix = randomBytes(6).toString('hex'),
  tempDir = os.tmpdir()
) {
  return path.join(tempDir, `karas-dev-relaunch-${pid}-${suffix}.json`)
}

export function cleanupDevRelaunchRequest(requestPath) {
  if (!requestPath) {
    return
  }
  try {
    rmSync(requestPath, { force: true })
  } catch {}
}

export function consumeDevRelaunchRequest(requestPath) {
  if (!requestPath || !existsSync(requestPath)) {
    return null
  }
  let raw = ''
  try {
    raw = readFileSync(requestPath, 'utf8')
  } catch {
    cleanupDevRelaunchRequest(requestPath)
    return null
  }
  cleanupDevRelaunchRequest(requestPath)
  try {
    const parsed = JSON.parse(raw)
    const args = Array.isArray(parsed?.args)
      ? parsed.args.filter((value) => typeof value === 'string')
      : null
    return { args }
  } catch {
    return { args: null }
  }
}

function hasRemoteDebuggingPortArg(args) {
  return args.some(
    (arg) => arg === '--remote-debugging-port' || arg.startsWith('--remote-debugging-port=')
  )
}

function stripElectronViteManagedArgs(args, baseArgs, electronEntry) {
  const withoutEntry = args.length > 0 && args[0] === electronEntry ? args.slice(1) : [...args]
  if (!hasRemoteDebuggingPortArg(baseArgs)) {
    return withoutEntry
  }
  const filtered = []
  for (let index = 0; index < withoutEntry.length; index++) {
    const arg = withoutEntry[index]
    if (arg === '--remote-debugging-port') {
      index += 1
      continue
    }
    if (arg.startsWith('--remote-debugging-port=')) {
      continue
    }
    filtered.push(arg)
  }
  return filtered
}

export function buildDevRelaunchArgs(baseForwardedArgs, requestedArgs, electronEntry = '.') {
  if (!Array.isArray(requestedArgs)) {
    return [...baseForwardedArgs]
  }
  const dashDashIndex = baseForwardedArgs.indexOf('--')
  const baseWithoutTail =
    dashDashIndex === -1 ? [...baseForwardedArgs] : baseForwardedArgs.slice(0, dashDashIndex)
  const extraArgs = stripElectronViteManagedArgs(
    requestedArgs,
    baseWithoutTail,
    electronEntry || '.'
  )
  return extraArgs.length > 0 ? [...baseWithoutTail, '--', ...extraArgs] : baseWithoutTail
}

function signalExitCode(signal) {
  if (signal === 'SIGINT') {
    return 130
  }
  if (signal === 'SIGTERM') {
    return 143
  }
  return 1
}

function terminateChildProcess(child, signal) {
  if (!child?.pid) {
    return
  }
  if (process.platform === 'win32') {
    const taskkill = spawn('taskkill', ['/pid', String(child.pid), '/t', '/f'], {
      stdio: 'ignore',
      windowsHide: true
    })
    taskkill.unref()
    return
  }
  try {
    process.kill(-child.pid, signal)
  } catch (error) {
    const code = error && typeof error === 'object' && 'code' in error ? error.code : null
    if (code !== 'ESRCH') {
      throw error
    }
  }
}

export function runSupervisedElectronViteDev({
  electronViteCli,
  forwardedArgs,
  isHelpOrVersion,
  buildChildEnv,
  onFirstSpawn,
  onShutdownBeforeExit
}) {
  const relaunchRequestPath = isHelpOrVersion ? null : createDevRelaunchRequestPath(process.pid)
  if (isHelpOrVersion) {
    delete process.env[DEV_RELAUNCH_REQUEST_PATH_ENV]
  }

  let child = null
  let didInitialSpawnHooks = false
  let isShuttingDown = false
  let forcedKillTimer = null

  function beginShutdown(signal) {
    if (isShuttingDown) {
      return
    }
    isShuttingDown = true
    cleanupDevRelaunchRequest(relaunchRequestPath)
    onShutdownBeforeExit?.()
    terminateChildProcess(child, signal)
    forcedKillTimer = setTimeout(() => {
      terminateChildProcess(child, 'SIGKILL')
    }, 5000)
  }

  function startElectronVite(currentArgs) {
    cleanupDevRelaunchRequest(relaunchRequestPath)
    const childEnv = buildChildEnv({
      ...process.env,
      ...(relaunchRequestPath ? { [DEV_RELAUNCH_REQUEST_PATH_ENV]: relaunchRequestPath } : {})
    })
    const nextChild = spawn(process.execPath, [electronViteCli, ...currentArgs], {
      stdio: 'inherit',
      env: childEnv,
      // Own process group so Ctrl+C terminates electron-vite’s Electron descendants on macOS too.
      detached: process.platform !== 'win32'
    })
    child = nextChild

    nextChild.once('spawn', () => {
      if (didInitialSpawnHooks) {
        return
      }
      didInitialSpawnHooks = true
      onFirstSpawn?.()
    })

    nextChild.on('error', (error) => {
      clearTimeout(forcedKillTimer)
      forcedKillTimer = null
      cleanupDevRelaunchRequest(relaunchRequestPath)
      console.error(error)
      process.exit(1)
    })

    nextChild.on('exit', (code, signal) => {
      clearTimeout(forcedKillTimer)
      forcedKillTimer = null
      if (!isShuttingDown && !signal && relaunchRequestPath) {
        const relaunchRequest = consumeDevRelaunchRequest(relaunchRequestPath)
        if (relaunchRequest) {
          console.error('[karas-dev] Restarting dev session after in-app relaunch...')
          startElectronVite(
            buildDevRelaunchArgs(forwardedArgs, relaunchRequest.args, process.env.ELECTRON_ENTRY)
          )
          return
        }
      }

      cleanupDevRelaunchRequest(relaunchRequestPath)
      onShutdownBeforeExit?.()
      if (isShuttingDown) {
        process.exit(signalExitCode(signal ?? 'SIGINT'))
        return
      }
      if (signal) {
        process.exit(signalExitCode(signal))
        return
      }
      process.exit(code ?? 1)
    })
  }

  process.on('SIGINT', () => {
    beginShutdown('SIGINT')
  })
  process.on('SIGTERM', () => {
    beginShutdown('SIGTERM')
  })

  startElectronVite(forwardedArgs)
}
