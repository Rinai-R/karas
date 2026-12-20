import type { ChildProcess } from 'node:child_process'
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync
} from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type * as ProcessHost from '@karas/process-host'
import { FD_CLOSING_EXEC_ARGS } from '../../daemon/launch/daemon-fd-closing-exec'
import {
  clearDevRelaunchRequest,
  flushPendingDevRelaunchRequest,
  relaunchWithoutNoNewPrivs
} from './relaunch-without-no-new-privs'

const { relaunch, spawnProcess, spawned } = vi.hoisted(() => {
  const children: ChildProcess[] = []
  return {
    relaunch: vi.fn(),
    spawnProcess: vi.fn(),
    spawned: children
  }
})

const electronApp = vi.hoisted(() => ({ isPackaged: false }))
vi.mock('electron', () => ({
  app: {
    relaunch,
    get isPackaged() {
      return electronApp.isPackaged
    }
  }
}))
vi.mock('@karas/process-host', async (importActual) => {
  const actual = await importActual<typeof ProcessHost>()
  spawnProcess.mockImplementation((...args: Parameters<typeof actual.spawnProcess>) => {
    const child = actual.spawnProcess(...args)
    spawned.push(child)
    return child
  })
  return { spawnProcess }
})

const MOUNT = '/tmp/.mount_orcaAbc'
const original = {
  platform: process.platform,
  execPath: process.execPath,
  resourcesPath: process.resourcesPath,
  argv: [...process.argv],
  env: { ...process.env }
}
let scratch = ''

function simulate(platform: NodeJS.Platform, execPath: string, env: NodeJS.ProcessEnv): void {
  Object.defineProperty(process, 'platform', { value: platform })
  Object.defineProperty(process, 'execPath', { value: execPath })
  process.env = { ...original.env, ...env }
}

beforeEach(() => {
  electronApp.isPackaged = false
  delete process.env.KARAS_DEV_RELAUNCH_REQUEST_PATH
  relaunch.mockReset()
  spawnProcess.mockClear()
  scratch = mkdtempSync(join(tmpdir(), 'karas-relaunch-without-no-new-privs-'))
})

afterEach(() => {
  for (const child of spawned.splice(0)) {
    // A failed spawn has no pid, and kill() would then signal the test runner's process group.
    if (child.pid !== undefined) {
      child.stdin?.end()
      child.kill()
    }
  }
  Object.defineProperty(process, 'platform', { value: original.platform })
  Object.defineProperty(process, 'execPath', { value: original.execPath })
  Object.defineProperty(process, 'resourcesPath', {
    value: original.resourcesPath,
    configurable: true
  })
  process.argv = [...original.argv]
  process.env = { ...original.env }
  rmSync(scratch, { recursive: true, force: true })
})

it.each<[NodeJS.Platform, Electron.RelaunchOptions?]>([
  ['darwin'],
  ['win32', { execPath: 'C:\\Karas\\Karas.exe', args: ['--admin'] }]
])('keeps app.relaunch on %s', (platform, options) => {
  simulate(platform, `${MOUNT}/karas-ide`, { APPIMAGE: '/home/u/karas.AppImage' })
  relaunch.mockReturnValue(false)

  expect(relaunchWithoutNoNewPrivs(options)).toBe(false)
  expect(relaunch).toHaveBeenCalledExactlyOnceWith(options)
  expect(spawned).toHaveLength(0)
})

it('writes the supervised dev relaunch request instead of calling app.relaunch when KARAS_DEV_RELAUNCH_REQUEST_PATH is set', async () => {
  const requestPath = join(scratch, 'dev-relaunch.json')
  simulate('darwin', `${MOUNT}/Electron`, {
    KARAS_DEV_RELAUNCH_REQUEST_PATH: requestPath,
    ELECTRON_RENDERER_URL: 'http://localhost:15266'
  })

  expect(relaunchWithoutNoNewPrivs({ args: ['.', '--recovery-test'] })).toBe(true)
  await flushPendingDevRelaunchRequest()
  expect(relaunch).not.toHaveBeenCalled()
  expect(existsSync(requestPath)).toBe(true)
  expect(JSON.parse(readFileSync(requestPath, 'utf8'))).toEqual({
    version: 1,
    args: ['.', '--recovery-test']
  })

  expect(relaunchWithoutNoNewPrivs()).toBe(true)
  await flushPendingDevRelaunchRequest()
  expect(JSON.parse(readFileSync(requestPath, 'utf8'))).toEqual({
    version: 1,
    args: null
  })

  clearDevRelaunchRequest()
  await flushPendingDevRelaunchRequest()
  expect(existsSync(requestPath)).toBe(false)
})

it('ignores KARAS_DEV_RELAUNCH_REQUEST_PATH in packaged builds and when execPath is overridden', () => {
  const requestPath = join(scratch, 'dev-relaunch.json')
  simulate('darwin', `${MOUNT}/Karas`, {
    KARAS_DEV_RELAUNCH_REQUEST_PATH: requestPath
  })

  electronApp.isPackaged = true
  relaunch.mockReturnValue(undefined)
  expect(relaunchWithoutNoNewPrivs()).toBe(true)
  expect(relaunch).toHaveBeenCalledTimes(1)
  expect(existsSync(requestPath)).toBe(false)

  electronApp.isPackaged = false
  expect(
    relaunchWithoutNoNewPrivs({ execPath: '/Applications/Karas.app/Contents/MacOS/Karas' })
  ).toBe(true)
  expect(relaunch).toHaveBeenCalledTimes(2)
  expect(existsSync(requestPath)).toBe(false)

  simulate('darwin', `${MOUNT}/Electron`, {
    KARAS_DEV_RELAUNCH_REQUEST_PATH: '   '
  })
  expect(relaunchWithoutNoNewPrivs()).toBe(true)
  expect(relaunch).toHaveBeenCalledTimes(3)
})

it('handles unwritable dev relaunch request paths without throwing or calling app.relaunch', async () => {
  const unwritableDirPath = join(scratch, 'existing-dir')
  mkdirSync(unwritableDirPath)
  simulate('darwin', `${MOUNT}/Electron`, {
    KARAS_DEV_RELAUNCH_REQUEST_PATH: unwritableDirPath
  })

  expect(relaunchWithoutNoNewPrivs()).toBe(true)
  await expect(flushPendingDevRelaunchRequest()).resolves.toBeUndefined()
  expect(relaunch).not.toHaveBeenCalled()
})

it('does not delete the dev relaunch request file when packaged', async () => {
  const requestPath = join(scratch, 'dev-relaunch.json')
  writeFileSync(requestPath, '{"version":1,"args":null}')
  simulate('darwin', `${MOUNT}/Karas`, {
    KARAS_DEV_RELAUNCH_REQUEST_PATH: requestPath
  })
  electronApp.isPackaged = true

  clearDevRelaunchRequest()
  await flushPendingDevRelaunchRequest()
  expect(existsSync(requestPath)).toBe(true)
})

// The helper waits on its parent through /proc, so it only waits on Linux.
describe.skipIf(process.platform !== 'linux')('Linux', () => {
  let appImage = ''
  let installed = ''
  let output = ''
  let fdClosingExec = ''
  let thisProcessPidFile = ''

  // Records what the relaunched process received.
  function writeRecorder(path: string): void {
    mkdirSync(dirname(path), { recursive: true })
    writeFileSync(
      path,
      `#!/bin/sh\n{ for a; do printf '%s\\n' "$a"; done; printf '%s\\n' "\${APPDIR-unset}" "$PATH"; } > '${output}'\n`
    )
    chmodSync(path, 0o755)
  }

  beforeEach(() => {
    appImage = join(scratch, 'karas.AppImage')
    installed = join(scratch, 'opt', 'Karas', 'karas-ide')
    output = join(scratch, 'relaunched')
    thisProcessPidFile = join(scratch, 'this-process.pid')
    // Stands in for orca-provider-exec exec'd in place in this Karas process: the helper runs as the
    // child of a stand-in process whose own parent never reaps it, so it stays a zombie once killed.
    mkdirSync(join(scratch, 'bin'))
    fdClosingExec = join(scratch, 'bin', 'orca-provider-exec')
    Object.defineProperty(process, 'resourcesPath', { value: scratch, configurable: true })
    writeRecorder(appImage)
    writeRecorder(installed)
    writeFileSync(
      fdClosingExec,
      [
        '#!/bin/sh',
        `[ "$1" = ${FD_CLOSING_EXEC_ARGS[0]} ] && [ "$2" = ${FD_CLOSING_EXEC_ARGS[1]} ] && [ "$7" = ${process.pid} ] || exit 64`,
        'shift 2',
        'exec 3<&0',
        `"$1" -c 's=$1 f=$2 c=$3 n=$4; shift 5; "$s" "$f" "$c" "$n" $$ "$@" <&3 3<&- & exec sleep 30 3<&-' this-process "$@" &`,
        `echo $! > '${thisProcessPidFile}'`,
        'exec sleep 30 3<&-',
        ''
      ].join('\n')
    )
    chmodSync(fdClosingExec, 0o755)
  })

  async function exitThisProcess(expected: string[]): Promise<void> {
    // stdin closes when Electron tears down Node, before Chromium shutdown finishes.
    spawned[0]!.stdin!.end()
    // ast-grep-ignore: test-no-real-time-wait -- proving the helper still waits for its parent needs a bounded real-time window
    await new Promise((resolve) => setTimeout(resolve, 300))
    expect(existsSync(output)).toBe(false)
    process.kill(Number(readFileSync(thisProcessPidFile, 'utf8')))
    await vi.waitFor(() => expect(readFileSync(output, 'utf8').split('\n')).toEqual(expected), {
      timeout: 5000
    })
  }

  it('runs a FUSE-mounted AppImage file through the fd-closing exec with the original args and a clean env only after this process exits', async () => {
    simulate('linux', `${MOUNT}/karas-ide`, {
      APPIMAGE: appImage,
      APPDIR: MOUNT,
      PATH: `${MOUNT}/usr/bin:/usr/bin:/bin`
    })
    const args = ['--flag', '/home/u/my repo', `$(touch ${scratch}/injected) "q" *;`]
    expect(relaunchWithoutNoNewPrivs({ args })).toBe(true)
    expect(relaunch).not.toHaveBeenCalled()
    expect(spawnProcess.mock.calls[0]?.[0]).toMatchObject({
      program: fdClosingExec,
      args: [
        ...FD_CLOSING_EXEC_ARGS,
        '/bin/sh',
        '-c',
        expect.any(String),
        'karas-relaunch',
        String(process.pid),
        appImage,
        ...args
      ]
    })
    // ast-grep-ignore: test-no-real-time-wait -- proving the AppImage has not run yet needs a bounded real-time window
    await new Promise((resolve) => setTimeout(resolve, 100))
    expect(existsSync(output)).toBe(false)

    await exitThisProcess([...args, 'unset', '/usr/bin:/bin', ''])
    expect(existsSync(join(scratch, 'injected'))).toBe(false)
  })

  it.each<[string, boolean, string[]]>([
    ['an installed build with its args', false, ['--open', '/home/u/repo']],
    ['a caller execPath without args', true, []]
  ])(
    'relaunches %s through the helper so it does not inherit NO_NEW_PRIVS',
    async (_, callerExecPath, expectedArgs) => {
      simulate('linux', callerExecPath ? join(scratch, 'old-karas') : installed, {
        PATH: '/usr/bin:/bin'
      })
      process.argv = [process.execPath, '--open', '/home/u/repo']

      expect(relaunchWithoutNoNewPrivs(callerExecPath ? { execPath: installed } : undefined)).toBe(
        true
      )
      expect(relaunch).not.toHaveBeenCalled()
      await exitThisProcess([...expectedArgs, 'unset', '/usr/bin:/bin', ''])
    }
  )

  it('falls back to app.relaunch only when the helper is missing and the binary outlives this process', () => {
    rmSync(fdClosingExec)
    relaunch.mockReturnValue(undefined)
    simulate('linux', installed, {})
    expect(relaunchWithoutNoNewPrivs()).toBe(true)
    expect(relaunch).toHaveBeenCalledExactlyOnceWith(undefined)

    relaunch.mockClear()
    simulate('linux', `${MOUNT}/karas-ide`, { APPIMAGE: appImage })
    expect(relaunchWithoutNoNewPrivs()).toBe(false)
    expect(relaunch).not.toHaveBeenCalled()
  })
})
