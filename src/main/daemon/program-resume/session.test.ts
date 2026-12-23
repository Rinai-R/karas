import { createHash, randomBytes } from 'node:crypto'
import { mkdtemp, readdir, readFile, rm, stat } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { openProgramSession, adoptProgramSession } from './session'
import { sealProgram, unsealProgram } from './handover'
import { programLaunch } from './launch'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'

let root: string
const open = (id = 'first', pane = 'tab:leaf') => {
  const env: Record<string, string> = { KARAS_PANE_KEY: pane }
  return openProgramSession(id, env).then((session) => ({ session, token: env.OSC7577_TOKEN }))
}
const encode = (s: string) => Buffer.from(s).toString('base64')
function wire(token: string, argv?: string[]) {
  const fields = argv ? `argv=${argv.map(encode).join(',')}:cwd=${encode(root)}` : 'clear=1'
  const body = `pid=${process.pid}:time=1700000000:${fields}`
  const signature = createHash('sha256').update(`${body}:${token}`).digest('hex')
  return `\x1b]7577;${body}:mac=${signature}\x07`
}
beforeEach(async () => {
  vi.useFakeTimers({ toFake: ['Date'], now: 1700000000000 })
  root = await mkdtemp(join(tmpdir(), 'program-session-'))
  vi.stubEnv('KARAS_USER_DATA_PATH', root)
})
afterEach(async () => {
  vi.useRealTimers()
  vi.unstubAllEnvs()
  await rm(root, { recursive: true, force: true })
})
it('recovers only the same pane after loss, preserving literal arguments without storing the key', async () => {
  const first = await open()
  const argv = ['demo', '', '$(touch nope)', '" ; false', '空 格']
  expect(first.session.feed(wire(first.token, argv))).toBe('')
  first.session.finish(false)
  const other = await open('other', 'tab:other')
  expect(other.session.saved).toBeNull()
  const next = await open('next')
  expect(next.token === first.token).toBe(false)
  expect(next.session.saved).toMatchObject({ argv, cwd: root })
  const dir = join(root, 'program-resume')
  const [file] = await readdir(dir)
  expect((await readFile(join(dir, file), 'utf8')).includes(first.token)).toBe(false)
  if (process.platform !== 'win32') {
    expect((await stat(join(dir, file))).mode & 0o777).toBe(0o600)
  }
  next.session.feed(wire(first.token))
  next.session.finish(false)
  expect((await open()).session.saved).toMatchObject({ argv })
})
it.skipIf(process.platform === 'win32')(
  'executes positional arguments in the original directory and returns to the shell',
  async () => {
    const { session, token } = await open()
    const args = ['', 'a b', '$(touch unexpected)', '; exit 12', "'", '中文']
    session.feed(
      wire(token, [
        process.execPath,
        '-e',
        `console.log(JSON.stringify(process.argv.slice(1)))`,
        ...args
      ])
    )
    session.finish(false)
    const next = await open()
    const plan = await programLaunch(next.session, '/bin/sh', {}, false)
    if (!plan || plan.failed) {
      throw new Error('missing restore')
    }
    const child = promisify(execFile)(plan.shellPath, plan.shellArgs, {
      cwd: plan.cwd,
      env: { HOME: root, PATH: process.env.PATH }
    })
    child.child.stdin?.end()
    const { stdout } = await child
    expect(JSON.parse(stdout)).toEqual(args)
    expect(await readdir(root)).toEqual(['program-resume'])
  }
)
it('retires an unavailable executable and requests a visible shell fallback', async () => {
  const { session, token } = await open()
  session.feed(wire(token, [join(root, 'not-installed')]))
  session.finish(false)
  const next = await open()
  expect(await programLaunch(next.session, 'shell', {}, false)).toEqual({ failed: true })
  expect((await open()).session.saved).toBeNull()
})
it('preserves a fragmented signed report only for its original live incarnation', async () => {
  const first = await open()
  const frame = wire(first.token, ['tool'])
  first.session.feed(frame.slice(0, 20))
  const key = randomBytes(32)
  const packed = sealProgram(first.session.handover(), key, 'a')
  expect(packed.includes(first.token)).toBe(false)
  expect(() => unsealProgram(packed, key, 'b')).toThrow()
  first.session.finish(false)
  const adopted = adoptProgramSession(unsealProgram(packed, key, 'a'))
  expect(adopted.feed(frame.slice(20))).toBe('')
  adopted.finish(false)
  expect((await open()).session.saved?.argv).toEqual(['tool'])
})
it.each(['clear', 'exit', 'operator', 'shell'])(
  'retires persisted commands on %s',
  async (reason) => {
    const { session, token } = await open()
    session.feed(wire(token, ['demo']))
    if (reason === 'clear') {
      session.feed(wire(token))
    }
    if (reason === 'shell') {
      session.shellReturned()
    }
    session.finish(reason === 'exit' || reason === 'operator')
    expect((await open()).session.saved).toBeNull()
  }
)
it('keeps a same-second clear across replay, handover and loss', async () => {
  const { session, token } = await open()
  const report = wire(token, ['tool'])
  session.feed(report + wire(token) + report)
  expect(session.handover().active).toBeNull()
  const next = adoptProgramSession(session.handover())
  session.finish(false)
  next.feed(report)
  next.finish(false)
  expect((await open()).session.saved).toBeNull()
  const other = adoptProgramSession(session.handover())
  other.feed(wire(token, ['different']))
  expect(other.handover().active?.argv).toEqual(['different'])
  other.finish(true)
})
