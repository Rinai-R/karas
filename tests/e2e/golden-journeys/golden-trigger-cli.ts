import { execFile } from 'node:child_process'
import { cp, mkdir, writeFile } from 'node:fs/promises'
import { basename, join } from 'node:path'
import { promisify } from 'node:util'
import { expect, type ElectronApplication } from '@stablyai/playwright-test'
import type { TriggerSnapshot } from '../../../src/shared/automations/trigger-management'
import type { PluginTriggerContribution } from '../../../src/shared/plugins/contributions/plugin-trigger-contribution'
import type { RuntimeRpcSuccess } from '../../../src/shared/remote-runtime/rpc/runtime-rpc-envelope'

export const forgePlugin = 'local.git-forge-demo'
export const forgeTemplate = `${forgePlugin}:merge-requests`
export const releasePlugin = 'local.release-monitor'

function releaseManifest(version: '1.0.0' | '2.0.0') {
  const triggers: PluginTriggerContribution[] = [
    {
      id: 'watch',
      source: 'release.watch',
      description: 'Watch a release',
      mode: 'loop',
      intervalMs: 30_000,
      maxRounds: 8,
      budgetMs: 600_000,
      eventTypes: ['round']
    },
    {
      id: 'updates',
      source: 'release.updates',
      description: 'Check release updates',
      mode: 'stream',
      transport: 'pull',
      eventTypes: ['release.updated'],
      configFields: [
        version === '1.0.0'
          ? {
              key: 'repo',
              label: 'Repository',
              type: 'repo',
              required: true,
              defaultValue: 'acme/service'
            }
          : { key: 'project', label: 'Project', type: 'string', required: true },
        { key: 'branch', label: 'Branch', type: 'string' }
      ]
    }
  ]
  return {
    manifestVersion: 2,
    execution: 'declarative',
    id: 'release-monitor',
    name: 'Release monitor',
    version,
    engines: { orca: '>=1.4.291' },
    contributes: { triggers }
  }
}

export async function triggerCommands(app: ElectronApplication) {
  const { profile, home } = await app.evaluate(({ app }) => ({
    profile: app.getPath('userData'),
    home: app.getPath('home')
  }))
  expect(basename(profile)).toMatch(/^karas-e2e-(userdata|restart)-/)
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
  const loadPlugin = async (fixture: string, pluginKey: string) => {
    await run('plugin', 'system', 'on')
    const load = ['plugin', 'dev', 'load', fixture]
    let fingerprint: string
    try {
      await run(...load)
      throw new Error(`${pluginKey} loaded without consent`)
    } catch (error) {
      if (!(error instanceof Error) || !('stdout' in error) || typeof error.stdout !== 'string') {
        throw error
      }
      const refusal = JSON.parse(error.stdout)
      expect(refusal).toMatchObject({
        ok: false,
        error: {
          code: 'approval_required',
          data: { pluginKey, approvalFingerprint: expect.any(String) }
        }
      })
      fingerprint = refusal.error.data.approvalFingerprint
    }
    const { stdout } = await run(...load, '--approve', fingerprint)
    expect(JSON.parse(stdout)).toMatchObject({
      ok: true,
      result: { pluginKey, approval: 'approve-flag' }
    })
  }
  const loadForge = async () => {
    // A dev load can generate type files. Keep the checkout untouched.
    const fixture = join(home, 'git-forge-demo')
    await cp(join(process.cwd(), 'examples', 'plugins', 'git-forge-demo'), fixture, {
      recursive: true
    })
    await loadPlugin(fixture, forgePlugin)
  }
  const loadReleaseMonitor = async (version: '1.0.0' | '2.0.0') => {
    const fixture = join(home, 'release-monitor')
    await mkdir(fixture, { recursive: true })
    await writeFile(join(fixture, 'orca-plugin.json'), JSON.stringify(releaseManifest(version)))
    await loadPlugin(fixture, releasePlugin)
  }
  return {
    cli,
    loadForge,
    loadReleaseMonitor,
    unloadForge: () => run('plugin', 'dev', 'unload', forgePlugin)
  }
}
