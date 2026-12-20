import type * as ChildProcess from 'node:child_process'
import { resolve } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'

const spawnMock = vi.hoisted(() =>
  vi.fn((_command: string, _args: string[], _options: { env?: NodeJS.ProcessEnv }) => ({
    once: vi.fn(),
    unref: vi.fn()
  }))
)
vi.mock('node:child_process', async (importOriginal) => ({
  ...(await importOriginal<typeof ChildProcess>()),
  spawn: spawnMock
}))

import { launchOrcaApp } from './launch'

describe('launchOrcaApp', () => {
  afterEach(() => {
    vi.unstubAllEnvs()
    spawnMock.mockClear()
  })

  it('keeps the WSL bridge caller context out of the app and its terminals', () => {
    vi.stubEnv('KARAS_OPEN_COMMAND', '')
    vi.stubEnv('KARAS_APP_EXECUTABLE', '/opt/karas/karas')
    vi.stubEnv('KARAS_USER_DATA_PATH', '/tmp/karas-launch-test-profile')
    vi.stubEnv('KARAS_CLI_CWD', '/home/me/repo')
    vi.stubEnv('KARAS_CLI_WSL_DISTRO', 'Ubuntu')

    launchOrcaApp()

    expect(spawnMock).toHaveBeenCalledTimes(1)
    const { env } = spawnMock.mock.calls[0][2]
    expect(env).not.toHaveProperty('KARAS_CLI_CWD')
    expect(env).not.toHaveProperty('KARAS_CLI_WSL_DISTRO')
    expect(env?.KARAS_USER_DATA_PATH).toBe(resolve('/tmp/karas-launch-test-profile'))
  })
})
