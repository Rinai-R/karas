import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import {
  buildDevRelaunchArgs,
  consumeDevRelaunchRequest,
  createDevRelaunchRequestPath
} from './dev-relaunch-handoff.mjs'
import { dropInheritedDevInstanceEnv } from '../instance-isolation/dev-instance-isolation.mjs'

const projectDir = path.resolve(import.meta.dirname, '../../../..')
const runnerPath = path.join(
  projectDir,
  'config/scripts/development/launch/run-electron-vite-dev.mjs'
)
const nodeExecutable = process.env.KARAS_TEST_NODE_EXECUTABLE ?? process.execPath

describe('dev-relaunch-handoff helpers', () => {
  let root = ''

  beforeEach(() => {
    root = mkdtempSync(path.join(tmpdir(), 'karas-dev-relaunch-unit-'))
  })

  afterEach(() => {
    rmSync(root, { recursive: true, force: true })
  })

  it('builds relaunch args while stripping entry and duplicate debug port flags', () => {
    const base = ['dev', '--remote-debugging-port=9527', '--', '--background-open']

    expect(buildDevRelaunchArgs(base, null)).toEqual(base)
    expect(buildDevRelaunchArgs(base, ['.'])).toEqual(['dev', '--remote-debugging-port=9527'])
    expect(
      buildDevRelaunchArgs(base, [
        '.',
        '--remote-debugging-port=9527',
        '--remote-debugging-port',
        '9999',
        '--karas-profile-state-desktop-recovery=abc'
      ])
    ).toEqual([
      'dev',
      '--remote-debugging-port=9527',
      '--',
      '--karas-profile-state-desktop-recovery=abc'
    ])
    expect(buildDevRelaunchArgs(['dev'], ['.', '--remote-debugging-port=9527'])).toEqual([
      'dev',
      '--',
      '--remote-debugging-port=9527'
    ])
  })

  it('consumes and removes valid or malformed request files, returning null when absent', () => {
    const requestPath = createDevRelaunchRequestPath(1234, 'abc', root)
    expect(consumeDevRelaunchRequest(requestPath)).toBeNull()

    writeFileSync(requestPath, JSON.stringify({ version: 1, args: ['.', '--flag', 42] }))
    expect(consumeDevRelaunchRequest(requestPath)).toEqual({ args: ['.', '--flag'] })
    expect(existsSync(requestPath)).toBe(false)

    writeFileSync(requestPath, '{not-json')
    expect(consumeDevRelaunchRequest(requestPath)).toEqual({ args: null })
    expect(existsSync(requestPath)).toBe(false)
  })

  it('drops inherited KARAS_DEV_RELAUNCH_REQUEST_PATH across checkouts', () => {
    const otherCheckout = path.join(root, 'other-checkout')
    const thisCheckout = path.join(root, 'this-checkout')
    const env = {
      KARAS_DEV_REPO_ROOT: otherCheckout,
      KARAS_DEV_RELAUNCH_REQUEST_PATH: path.join(root, 'parent-relaunch.json')
    }
    dropInheritedDevInstanceEnv(env, thisCheckout)
    expect(env.KARAS_DEV_RELAUNCH_REQUEST_PATH).toBeUndefined()
  })
})

describe('run-electron-vite-dev supervised relaunch handoff', () => {
  let root = ''

  beforeEach(() => {
    root = mkdtempSync(path.join(tmpdir(), 'karas-dev-relaunch-handoff-'))
  })

  afterEach(() => {
    rmSync(root, { recursive: true, force: true })
  })

  function runWithFakeCli(scriptSource, extraArgs = []) {
    const logPath = path.join(root, 'invocations.jsonl')
    const fakeCliPath = path.join(root, 'fake-electron-vite.mjs')
    const profileDir = path.join(root, 'profile')
    mkdirSync(profileDir, { recursive: true })
    writeFileSync(fakeCliPath, scriptSource)

    const result = spawnSync(nodeExecutable, [runnerPath, ...extraArgs], {
      env: {
        ...process.env,
        TEST_LOG_PATH: logPath,
        KARAS_ELECTRON_VITE_CLI: fakeCliPath,
        KARAS_VITE_CLI: fakeCliPath,
        KARAS_DEV_USER_DATA_PATH: profileDir,
        KARAS_SKIP_DEV_CLI_PREPARE: '1',
        KARAS_SKIP_DEV_ELECTRON_APP_PREPARE: '1',
        KARAS_SKIP_DEV_WEB_PREPARE: '1'
      },
      encoding: 'utf8',
      timeout: 15_000
    })
    const runs = existsSync(logPath)
      ? readFileSync(logPath, 'utf8')
          .trim()
          .split('\n')
          .filter(Boolean)
          .map((line) => JSON.parse(line))
      : []
    return { result, runs }
  }

  it('restarts electron-vite when the child writes the dev relaunch request file', () => {
    const { result, runs } = runWithFakeCli(
      [
        "import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs'",
        'const logPath = process.env.TEST_LOG_PATH',
        'const requestPath = process.env.KARAS_DEV_RELAUNCH_REQUEST_PATH || null',
        "const prior = existsSync(logPath) ? readFileSync(logPath, 'utf8').trim().split('\\n').filter(Boolean).length : 0",
        "appendFileSync(logPath, JSON.stringify({ run: prior + 1, argv: process.argv.slice(2), requestPath }) + '\\n')",
        'if (prior === 0 && requestPath) {',
        "  writeFileSync(requestPath, JSON.stringify({ version: 1, args: ['.', '--recovered'] }))",
        '}',
        'process.exit(0)'
      ].join('\n')
    )

    expect(result.status).toBe(0)
    expect(runs).toHaveLength(2)
    expect(runs[0].requestPath).toBeTruthy()
    expect(runs[1].argv.slice(-2)).toEqual(['--', '--recovered'])
    expect(existsSync(runs[0].requestPath)).toBe(false)
  })

  it('exits once without restarting on a normal quit', () => {
    const { result, runs } = runWithFakeCli(
      [
        "import { appendFileSync } from 'node:fs'",
        "appendFileSync(process.env.TEST_LOG_PATH, JSON.stringify({ requestPath: process.env.KARAS_DEV_RELAUNCH_REQUEST_PATH || null }) + '\\n')",
        'process.exit(0)'
      ].join('\n')
    )

    expect(result.status).toBe(0)
    expect(runs).toHaveLength(1)
    expect(runs[0].requestPath).toBeTruthy()
    expect(existsSync(runs[0].requestPath)).toBe(false)
  })

  it('does not restart when the child exits by signal even if a request file was written', () => {
    const { result, runs } = runWithFakeCli(
      [
        "import { appendFileSync, writeFileSync } from 'node:fs'",
        'const requestPath = process.env.KARAS_DEV_RELAUNCH_REQUEST_PATH',
        "appendFileSync(process.env.TEST_LOG_PATH, JSON.stringify({ requestPath }) + '\\n')",
        'if (requestPath) {',
        '  writeFileSync(requestPath, JSON.stringify({ version: 1, args: null }))',
        '}',
        "process.kill(process.pid, 'SIGTERM')"
      ].join('\n')
    )

    expect(result.status).toBe(143)
    expect(runs).toHaveLength(1)
    expect(existsSync(runs[0].requestPath)).toBe(false)
  })

  it('does not pass KARAS_DEV_RELAUNCH_REQUEST_PATH when invoked with --help', () => {
    const { result, runs } = runWithFakeCli(
      [
        "import { appendFileSync } from 'node:fs'",
        "appendFileSync(process.env.TEST_LOG_PATH, JSON.stringify({ requestPath: process.env.KARAS_DEV_RELAUNCH_REQUEST_PATH || null }) + '\\n')",
        'process.exit(0)'
      ].join('\n'),
      ['--help']
    )

    expect(result.status).toBe(0)
    expect(runs).toHaveLength(1)
    expect(runs[0].requestPath).toBeNull()
  })
})
