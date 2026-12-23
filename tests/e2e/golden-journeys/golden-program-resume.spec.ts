import { expect, test } from '@stablyai/playwright-test'
import { existsSync, readdirSync, symlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { cleanupE2EDaemons } from '../desktop/electron-fixtures/electron-process-shutdown'
import { createRestartSession } from '../desktop/electron-fixtures/orca-restart'
import {
  bootstrapFirstLaunch,
  bootstrapRestoredLaunch
} from '../terminal/retention/terminal-restart-persistence'
import { getTerminalContent } from '../terminal/layout/terminal-pane-identity'
import { createSeededTestRepo } from '../workspaces/repository-fixtures/seeded-test-repo'
import { cleanupTestRepository } from '../global-teardown'

const program = `
const {createHash}=require('node:crypto')
const token=process.env.OSC7577_TOKEN
if(!token || !/^P7577_[A-Za-z0-9_-]{43}$/.test(token)) process.exit(2)
const encode=value=>Buffer.from(value).toString('base64')
function report(payload){
 const body='pid='+process.pid+':time='+Math.floor(Date.now()/1000)+':'+payload
 const mac=createHash('sha256').update(body+':'+token).digest('hex')
 process.stdout.write('\\x1b]7577;'+body+':mac='+mac+'\\x07')
}
if(process.argv[2]==='second'){
 report('clear=1')
 console.log('PROGRAM_RESTORED',process.argv[3])
}else{
 const argv=[process.execPath,__filename,'second','literal $HOME']
 report('argv='+argv.map(encode).join(',')+':cwd='+encode(process.cwd()))
 console.log('PROGRAM_READY')
 process.stdin.resume()
}`

// oxlint-disable-next-line no-empty-pattern -- This journey owns both launches.
test('a signed program survives daemon loss and clears before returning to a shell', async ({}, testInfo) => {
  test.skip(process.platform === 'win32', 'The initial fixture command uses POSIX shell quoting.')
  // Two cold desktop launches and daemon shutdown share this deadline.
  test.setTimeout(180000)
  const repo = createSeededTestRepo({ publishPath: false })
  const session = createRestartSession(testInfo)
  const records = join(session.userDataDir, 'program-resume')
  const files = () =>
    existsSync(records) ? readdirSync(records).filter((name) => /^[a-f0-9]{64}$/.test(name)) : []
  let app: Awaited<ReturnType<typeof session.launch>>['app'] | undefined
  try {
    writeFileSync(join(repo, 'report.cjs'), program)
    symlinkSync(process.execPath, join(repo, 'fixture-node'))
    const first = await session.launch()
    app = first.app
    const { worktreeId, ptyId } = await bootstrapFirstLaunch(first.page, repo)
    await first.page.evaluate(
      (id) => window.api.pty.write(id, './fixture-node ./report.cjs\r', 'driving'),
      ptyId
    )
    await expect
      .poll(() => getTerminalContent(first.page), { timeout: 30000 })
      .toContain('PROGRAM_READY')
    await expect.poll(files).toHaveLength(1)
    await session.close(app)
    app = undefined
    await cleanupE2EDaemons(session.userDataDir)
    const second = await session.launch()
    app = second.app
    await bootstrapRestoredLaunch(second.page, worktreeId)
    await expect
      .poll(() => getTerminalContent(second.page), { timeout: 30000 })
      .toContain('PROGRAM_RESTORED literal $HOME')
    await expect.poll(files).toHaveLength(0)
    const content = await getTerminalContent(second.page)
    expect(content).not.toContain('7577;pid=')
    await second.page.locator('.xterm:visible').first().click()
    await second.page.keyboard.type('echo SHELL_$((20+22))')
    await second.page.keyboard.press('Enter')
    await expect.poll(() => getTerminalContent(second.page)).toContain('SHELL_42')
    if (process.env.KARAS_RESUME_EVIDENCE) {
      await second.page.screenshot({
        path: join(process.env.KARAS_RESUME_EVIDENCE, 'restored.png')
      })
    }
  } finally {
    await session.dispose(app)
    cleanupTestRepository(repo)
  }
})
