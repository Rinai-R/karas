import { expect, it, onTestFinished, vi } from 'vitest'
import { spawnIpcPty } from './ipc-pty-spawn-request'

it('keeps the pane and PTY identity without replaying an explicit launch on a cold reattach', async () => {
  const spawn = vi.fn().mockResolvedValue({ id: 'pty-1' })
  vi.stubGlobal('window', { api: { pty: { spawn } } })
  onTestFinished(() => {
    vi.unstubAllGlobals()
  })

  const pane = {
    worktreeId: 'workspace',
    tabId: 'tab',
    leafId: '11111111-1111-4111-8111-111111111111'
  }
  const env = { KARAS_PANE_KEY: `${pane.tabId}:${pane.leafId}` }
  const startup = {
    ...pane,
    env: { ...env, KARAS_AGENT_LAUNCH_TOKEN: 'first-launch' },
    envToDelete: ['PROFILE'],
    launchToken: 'first-launch',
    command: 'run-session',
    resumeProviderSession: { key: 'session_id' as const, id: 'selected-session' }
  }
  const connect = { url: '', callbacks: {} }
  await spawnIpcPty(startup, connect)
  expect(spawn).toHaveBeenCalledWith(expect.objectContaining(startup))

  await spawnIpcPty(startup, { ...connect, replacementShellEnv: env }, 'pty-1')
  const replacement = spawn.mock.calls[1][0]
  expect(replacement).toMatchObject({ ...pane, sessionId: 'pty-1' })
  expect(replacement.env).toEqual(env)
  expect(replacement.command).toBeUndefined()
  expect(replacement.launchToken).toBeUndefined()
  expect(replacement.resumeProviderSession).toBeUndefined()
  expect(replacement.envToDelete).toBeUndefined()
})
