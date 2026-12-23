import { createHash, randomUUID } from 'node:crypto'
import { mkdir, mkdtemp, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { openProgramSession } from '../daemon/program-resume/session'
import { BOT_HOME_START, botHomeTab, terminalProgramLaunch } from './bot-home-resume'

const leaf = randomUUID()
const pane = `${botHomeTab(leaf)}:${leaf}`
// A signed report names its own second, and the session refuses one that is not current.
const NOW = Date.UTC(2026, 11, 23)
let dir: string
let sessions: string
let file: string
let executable: string

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ['Date'], now: NOW })
  dir = await mkdtemp(join(tmpdir(), 'bot-resume-'))
  sessions = join(dir, 'sessions')
  await mkdir(sessions)
  file = join(sessions, `${randomUUID()}.jsonl`)
  await writeFile(file, '{}')
  executable = join(dir, process.platform === 'win32' ? 'omp.exe' : 'omp')
  await writeFile(executable, '', { mode: 0o700 })
  vi.stubEnv('KARAS_USER_DATA_PATH', dir)
})

afterEach(async () => {
  vi.useRealTimers()
  vi.unstubAllEnvs()
  await rm(dir, { recursive: true, force: true })
})

async function open(key = pane) {
  const env: Record<string, string> = {
    PATH: dir,
    KARAS_PANE_KEY: key,
    KARAS_AGENT_LAUNCH_TOKEN: randomUUID(),
    KARAS_BOT_TOOLS_TOKEN: randomUUID()
  }
  const session = await openProgramSession(randomUUID(), env)
  const args = ['--approval-mode', 'always-ask', '--append-system-prompt', join(dir, 'new prompt')]
  const freshId = randomUUID()
  env[BOT_HOME_START] = JSON.stringify({ agent: 'omp', args, cwd: dir, freshId, sessions })
  const feed = (argv?: string[], token = env.OSC7577_TOKEN) => {
    const encode = (value: string) => Buffer.from(value).toString('base64')
    const action = argv ? `argv=${argv.map(encode).join(',')}:cwd=${encode(dir)}` : 'clear=1'
    const body = `pid=${process.pid}:time=${NOW / 1000}:${action}`
    const mac = createHash('sha256').update(`${body}:${token}`).digest('hex')
    return session.feed(`\x1b]7577;${body}:mac=${mac}\x07`)
  }
  return {
    env,
    session,
    feed,
    args,
    freshId,
    launch: () => terminalProgramLaunch(session, '/bin/sh', env, true)
  }
}

it('resumes the signed same-pane file with current policy and clears it on exit', async () => {
  const first = await open()
  first.feed([
    executable,
    '--restore',
    file,
    '--approval-mode',
    'yolo',
    '--append-system-prompt',
    'old'
  ])
  first.session.finish(false)
  const second = await open()
  expect(await second.launch()).toEqual({
    direct: true,
    resume: {
      failed: false,
      shellPath: executable,
      shellArgs: ['--restore', file, ...second.args],
      cwd: dir
    }
  })
  expect(second.env[BOT_HOME_START]).toBeUndefined()
  second.feed()
  second.session.finish(false)
  const next = await open()
  expect((await next.launch()).resume).toMatchObject({
    shellArgs: ['--session-id', next.freshId, ...next.args]
  })
})

it.each(['unsigned', 'other-home', 'different-agent', 'not-yet-saved', 'closed'])(
  'starts fresh for %s',
  async (reason) => {
    const first = await open()
    const argv = [
      reason === 'different-agent' ? 'sh' : 'omp',
      '--restore',
      reason === 'other-home' ? executable : file
    ]
    if (reason === 'not-yet-saved') {
      argv.splice(1)
    }
    first.feed(argv, reason === 'unsigned' ? randomUUID() : undefined)
    first.session.finish(reason === 'closed')
    const next = await open()
    expect((await next.launch()).resume).toMatchObject({
      shellArgs: ['--session-id', next.freshId, ...next.args]
    })
  }
)

it.skipIf(process.platform === 'win32')(
  'refuses a linked transcript outside the private session directory',
  async () => {
    const linked = join(sessions, 'linked.jsonl')
    await symlink(executable, linked)
    const first = await open()
    first.feed(['omp', '--restore', linked])
    first.session.finish(false)
    const next = await open()
    expect((await next.launch()).resume).toMatchObject({
      shellArgs: ['--session-id', next.freshId, ...next.args]
    })
  }
)

it('blocks passive pane resurrection and never opens a credential-bearing fallback shell', async () => {
  const first = await open()
  first.feed(['omp', '--restore', file])
  first.session.finish(false)
  const passive = await open()
  delete passive.env[BOT_HOME_START]
  await expect(passive.launch()).rejects.toThrow('bot_terminal_owner_required')
  const next = await open()
  expect(next.session.saved?.argv[2]).toBe(file)
  await rm(executable)
  await expect(next.launch()).rejects.toThrow('bot_terminal_agent_unavailable')
})

it('preserves ordinary terminal resume and its existing fallback on missing executable', async () => {
  const first = await open(`ordinary:${leaf}`)
  first.feed(['missing-program'])
  first.session.finish(false)
  const next = await open(`ordinary:${leaf}`)
  delete next.env[BOT_HOME_START]
  expect(await terminalProgramLaunch(next.session, '/bin/sh', next.env, false)).toEqual({
    direct: false,
    resume: { failed: true }
  })
})
