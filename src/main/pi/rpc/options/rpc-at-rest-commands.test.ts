import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { agentSessionRecordFixture } from '../../../native-chat/testing/agent-session-record-test-fixture'
import { createStructuredAgentSessionCommandReads } from '../../../native-chat/agent-session-wire/options/structured-agent-session-command-reads'
import type { StructuredAgentSessionHostDeps } from '../../../native-chat/agent-session-wire/host/structured-agent-session-host-types'
import type { ProviderProcessLaunch } from '../../../provider-process/provider-process-launch'
import {
  bindAtRestCommandContexts,
  retireAtRestCommandSettings
} from '../../../native-chat/agent-session-wire/options/at-rest-command-context'
import { PiAtRestCommandCatalog, type PiAtRestCommandDeps } from './rpc-at-rest-commands'

const piRecord = (sessionId = 'pi-chat') =>
  agentSessionRecordFixture({
    sessionId,
    provider: 'pi',
    accountHome: { variable: 'PI_CODING_AGENT_DIR', path: '/accounts/pi' }
  })

let workspace: string

type Rig = {
  catalog: PiAtRestCommandCatalog
  launches: ProviderProcessLaunch[]
  requests: string[]
  closed: () => number
}

function rig(overrides: Partial<PiAtRestCommandDeps> = {}, hang = false): Rig {
  const launches: ProviderProcessLaunch[] = []
  const requests: string[] = []
  let closed = 0
  const catalog = new PiAtRestCommandCatalog({
    resolveWorkspacePath: async () => workspace,
    resolveEnvironment: async () => ({ PATH: '/bin' }),
    resolveCommand: () => '/configured/pi',
    probeVersion: async () => ({ version: '1.7.0' }),
    connect: (launch) => {
      launches.push(launch)
      return {
        request: async (command) => {
          requests.push(command)
          if (hang) {
            return new Promise(() => {})
          }
          if (command === 'get_commands') {
            return {
              commands: [{ name: 'picker-probe', description: 'Picker probe', source: 'extension' }]
            }
          }
          throw new Error(`unexpected request ${command}`)
        },
        close: async () => {
          closed += 1
        }
      }
    },
    ...overrides
  })
  return { catalog, launches, requests, closed: () => closed }
}

beforeEach(async () => {
  workspace = await mkdtemp(join(tmpdir(), 'karas-48023-pi-commands-'))
})

afterEach(async () => {
  await rm(workspace, { recursive: true, force: true })
})

describe('PiAtRestCommandCatalog', () => {
  it('reloads the selected skills after a settings change and never passes scratch access', async () => {
    const record = piRecord()
    let openUi = true
    const { catalog, launches } = rig({
      resolveEnvironment: async () => ({
        PATH: '/bin',
        KARAS_CHAT_SCRATCH_DIR: '/other-chat',
        KARAS_CHAT_VISUALS_DIR: '/legacy'
      }),
      resolveVisualsSkill: async ({ sessionId }) =>
        openUi && sessionId === record.sessionId
          ? { pluginDir: '/selected', skillsRoot: '/selected/skills' }
          : null
    })
    const unbind = bindAtRestCommandContexts([catalog])
    try {
      await catalog.settled(record, 5_000, true)
      expect(launches[0].args).toContain('/selected/skills')
      expect(launches[0].env).not.toHaveProperty('KARAS_CHAT_SCRATCH_DIR')
      expect(launches[0].env).not.toHaveProperty('KARAS_CHAT_VISUALS_DIR')
      expect(launches[0].envToDelete).toEqual(
        expect.arrayContaining(['KARAS_CHAT_SCRATCH_DIR', 'KARAS_CHAT_VISUALS_DIR'])
      )
      openUi = false
      retireAtRestCommandSettings(['nativeChatOpenUi'])
      await catalog.settled(record, 5_000, true)
      expect(launches[1].args).not.toContain('--skill')
    } finally {
      unbind()
      await catalog.closeAll()
    }
  })

  it('reports extension commands to an explicit read without a prompt or session', async () => {
    const { catalog, launches, requests, closed } = rig()
    const commands = await catalog.settled(piRecord(), 5_000, true)
    expect(commands).toEqual([
      { name: 'picker-probe', kind: 'command', description: 'Picker probe' }
    ])
    expect(launches).toHaveLength(1)
    expect(launches[0].cwd).toBe(workspace)
    expect(launches[0].args).toContain('--no-session')
    expect(launches[0].args).toEqual(expect.arrayContaining(['--mode', 'rpc']))
    // Trust stays Pi's own saved decision; the probe must never grant it.
    expect(launches[0].args).not.toContain('--approve')
    expect(requests).toEqual(['get_commands'])
    expect(closed()).toBe(1)
    await catalog.closeAll()
  })

  it('starts no Pi process for a passive read until an explicit read joins', async () => {
    const { catalog, launches } = rig()
    const record = piRecord()
    expect(catalog.read(record)).toBeUndefined()
    // ast-grep-ignore: test-no-real-time-wait -- proving a negative: a wrongly eager probe has no observable signal, so give it real time to spawn
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(launches).toHaveLength(0)
    // The menu open promotes the waiting eager scan instead of starting a second one.
    const commands = await catalog.settled(record, 5_000, true)
    expect(commands?.map((command) => command.name)).toEqual(['picker-probe'])
    expect(launches).toHaveLength(1)
    await catalog.closeAll()
  })

  it('refuses records that are not local legacy-home Pi chats', async () => {
    const { catalog, launches } = rig()
    const foreign = {
      ...piRecord(),
      location: { ...piRecord().location, executionHostId: 'ssh:remote-host' as const }
    }
    expect(await catalog.settled(foreign, 1_000, true)).toBeUndefined()
    expect(
      await catalog.settled({ ...piRecord(), provider: 'claude' }, 1_000, true)
    ).toBeUndefined()
    expect(launches).toHaveLength(0)
    await catalog.closeAll()
  })

  it('closes a hung probe on disposal', async () => {
    const { catalog, launches, closed } = rig({}, true)
    const settled = catalog.settled(piRecord(), 10_000, true)
    await vi.waitFor(() => expect(launches).toHaveLength(1))
    await catalog.closeAll()
    expect(closed()).toBe(1)
    expect(await settled).toBeUndefined()
  })

  it('does not accrue failure backoff when passive reads outlive the scan timeout', async () => {
    vi.useFakeTimers()
    try {
      const { catalog, launches } = rig()
      const record = piRecord()
      for (let i = 0; i < 4; i++) {
        expect(catalog.read(record)).toBeUndefined()
        await vi.advanceTimersByTimeAsync(25_000)
      }
      expect(launches).toHaveLength(0)
      expect(catalog.snapshot(record)).toEqual({
        commands: undefined,
        commandsPending: false,
        retryableFailure: false
      })
      const commands = await catalog.settled(record, 5_000, true)
      expect(commands?.map((command) => command.name)).toEqual(['picker-probe'])
      expect(launches).toHaveLength(1)
      await catalog.closeAll()
    } finally {
      vi.useRealTimers()
    }
  })

  it('yields to the live catalog once the session is open', async () => {
    const { catalog } = rig()
    const record = piRecord()
    const live = [{ name: 'live-only', kind: 'command' as const }]
    const reads = createStructuredAgentSessionCommandReads(
      () =>
        // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: command reads touch only readCommands, atRestCommands and getRecord
        ({
          adapter: { readCommands: () => live, atRestCommands: catalog },
          store: { getRecord: () => record }
        }) as unknown as Pick<StructuredAgentSessionHostDeps, 'adapter' | 'store'>
    )
    expect(await reads.settled(record.sessionId, true)).toEqual({
      commands: live,
      commandsPending: false
    })
    await catalog.closeAll()
  })
})
