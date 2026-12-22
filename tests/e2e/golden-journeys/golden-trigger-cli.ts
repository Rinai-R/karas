import { execFile } from 'node:child_process'
import { cp } from 'node:fs/promises'
import { basename, join } from 'node:path'
import { promisify } from 'node:util'
import { expect, type ElectronApplication } from '@stablyai/playwright-test'
import type { TriggerSnapshot } from '../../../src/shared/automations/trigger-management'
import type { RuntimeRpcSuccess } from '../../../src/shared/remote-runtime/rpc/runtime-rpc-envelope'

export const forgePlugin = 'local.git-forge-demo'
export const forgeTemplate = `${forgePlugin}:merge-requests`

export async function triggerCommands(app: ElectronApplication) {
  const { profile, home } = await app.evaluate(({ app }) => ({
    profile: app.getPath('userData'),
    home: app.getPath('home')
  }))
  expect(basename(profile)).toMatch(/^karas-e2e-userdata-/)
  // An inherited CLI environment could redirect a dev install to the developer's running app.
  const env = {
    ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('KARAS_'))),
    HOME: home,
    USERPROFILE: home,
    KARAS_BACKGROUND_LAUNCH: '1',
    KARAS_USER_DATA_PATH: profile
  }
  const exec = promisify(execFile)
  const run = (...args: string[]) =>
    exec(process.execPath, [join(process.cwd(), 'out', 'cli', 'index.js'), ...args, '--json'], {
      env
    })
  const cli = async (...args: string[]) => {
    const { stdout } = await run('automations', 'triggers', ...args)
    const response: RuntimeRpcSuccess<TriggerSnapshot> = JSON.parse(stdout)
    return response.result
  }
  const loadForge = async () => {
    // A dev load can generate type files. Keep the checkout untouched.
    const fixture = join(home, 'git-forge-demo')
    await cp(join(process.cwd(), 'examples', 'plugins', 'git-forge-demo'), fixture, {
      recursive: true
    })
    await run('plugin', 'system', 'on')
    const load = ['plugin', 'dev', 'load', fixture]
    let fingerprint: string
    try {
      await run(...load)
      throw new Error('Worker started without consent')
    } catch (error) {
      if (!(error instanceof Error) || !('stdout' in error) || typeof error.stdout !== 'string') {
        throw error
      }
      const refusal = JSON.parse(error.stdout)
      expect(refusal).toMatchObject({
        ok: false,
        error: {
          code: 'approval_required',
          data: { pluginKey: forgePlugin, approvalFingerprint: expect.any(String) }
        }
      })
      fingerprint = refusal.error.data.approvalFingerprint
    }
    const { stdout } = await run(...load, '--approve', fingerprint)
    expect(JSON.parse(stdout)).toMatchObject({
      ok: true,
      result: { pluginKey: forgePlugin, approval: 'approve-flag' }
    })
  }
  return { cli, loadForge, unloadForge: () => run('plugin', 'dev', 'unload', forgePlugin) }
}
