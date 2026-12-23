import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const handlers = vi.hoisted(() => new Map<string, (...args: unknown[]) => unknown>())
vi.mock('electron', async (original) => ({
  ...(await original<object>()),
  ipcMain: {
    handle: (channel: string, handler: (...args: unknown[]) => unknown) =>
      handlers.set(channel, handler)
  }
}))

import { randomUUID } from 'node:crypto'
import {
  closeTestStores,
  createStore,
  readDataFile,
  testState,
  writeDataFile
} from '../../persistence-test-harness'
import { dropInvalidWorkspaceLayoutsAtLoad } from '../../restoring-sessions/invalid-workspace-layout-purge'
import { RuntimeWorkspaceSessionController } from '../../../runtime/workspaces/session-hosts/runtime-workspace-session-controller'
import { hostWorktreeTarget } from '../../../../shared/worktree/host-qualified-identity'
import { registerSessionHandlers } from '../../../ipc/session'
import type { OrcaRuntimeService } from '../../../runtime/orca-runtime'
import { sessionPartitions } from '../../migrating-orcad-catalog/source/sessions/orcad-source-workspace-session-fragments'
import { getDefaultWorkspaceSession } from '../../../../shared/orca-profiles/constants'
import { personWorkspaceKey } from '../../../../shared/workspace/identity/person-workspace-key'
import { TEAMMATE_HOMES_SESSION_PARTITION as TEAM } from '../../../../shared/workspace-session/teammate-homes-session-partition'

const K = personWorkspaceKey({ folderWorkspaceId: 'home-1', botId: 'bot-1', accountId: 'usr_mate' })

/** A store whose teammate opened one browser tab in their own list. */
async function storeWithTeammateTab() {
  const store = createStore()
  const applied = await store.applyLayoutCommand({ type: 'openBrowserTab', workspace: K }, [TEAM])
  expect(applied).toMatchObject({ ok: true })
  return store
}

beforeEach(() => {
  testState.dir = mkdtempSync(join(tmpdir(), 'karas-teammate-homes-'))
})

afterEach(async () => {
  await closeTestStores()
  handlers.clear()
  rmSync(testState.dir, { recursive: true, force: true })
})

describe("the teammates' session partition", () => {
  it('survives a restart, and its writes never reach the local partition', async () => {
    const local = structuredClone(createStore().getWorkspaceSession('local'))
    const store = await storeWithTeammateTab()
    store.flush()

    const reloaded = createStore()
    const team = reloaded.getWorkspaceSession(TEAM)
    expect(team.tabGroups?.[K]).toHaveLength(1)
    expect(team.unifiedTabs?.[K]).toHaveLength(1)
    expect(reloaded.getWorkspaceSession('local')).toEqual(local)
    // No host enumeration names it: it is no machine.
    expect(reloaded.getWorkspaceSessionHostIds()).toEqual(['local'])
  })

  it.each(['sleepingAgents', 'sleepingAgentSessionsByPaneKey'])(
    'discards %s on upgrade and stale saves without losing the local or teammate layout',
    async (field) => {
      const store = await storeWithTeammateTab()
      const tabId = randomUUID()
      const leafId = randomUUID()
      const workspace = 'folder:home-1'
      const created = await store.applyLayoutCommand(
        { type: 'createTerminalTab', workspace, tabId, leafId },
        ['local']
      )
      expect(created).toMatchObject({ ok: true })
      store.flush()
      await closeTestStores()
      const state = readDataFile()
      const legacy = {
        [field]: {
          [`${tabId}:${leafId}`]: {
            paneKey: `${tabId}:${leafId}`,
            tabId,
            worktreeId: workspace,
            agent: 'claude',
            providerSession: { key: 'session_id', id: 'previous-session' },
            launchConfig: { agentCommand: 'previous-command', agentArgs: '', agentEnv: {} },
            prompt: '',
            state: 'done',
            capturedAt: 1,
            updatedAt: 1
          }
        }
      }
      writeDataFile({
        ...state,
        ...legacy,
        settings: { ...state.settings, ...legacy },
        ui: { ...state.ui, ...legacy },
        workspaceSession: { ...state.workspaceSession, ...legacy },
        workspaceSessionsByHostId: {
          [TEAM]: { ...state.workspaceSessionsByHostId?.[TEAM], ...legacy }
        }
      })
      const upgraded = createStore()
      const layouts = [
        ['local', workspace],
        [TEAM, K]
      ] as const
      for (const [host, key] of layouts) {
        const session = upgraded.getWorkspaceSession(host)
        expect(session.unifiedTabs?.[key]).toHaveLength(1)
        expect(session).not.toHaveProperty(field)
      }
      upgraded.flush()
      const saved = readDataFile()
      expect(saved).not.toHaveProperty(field)
      expect(saved.settings).not.toHaveProperty(field)
      expect(saved.ui).not.toHaveProperty(field)
      expect(saved.workspaceSession).not.toHaveProperty(field)
      expect(saved.workspaceSessionsByHostId?.[TEAM]).not.toHaveProperty(field)

      // A stale client can still save a pre-upgrade snapshot after migration.
      upgraded.setWorkspaceSession({ ...upgraded.getWorkspaceSession(TEAM), ...legacy }, TEAM)
      upgraded.patchWorkspaceSession({ activeTabId: null, ...legacy })
      upgraded.flush()
      const rewritten = readDataFile()
      expect(rewritten.workspaceSession).not.toHaveProperty(field)
      expect(rewritten.workspaceSessionsByHostId?.[TEAM]).not.toHaveProperty(field)
    }
  )

  it('is never listed, read or written by the window', async () => {
    const store = await storeWithTeammateTab()
    const team = structuredClone(store.getWorkspaceSession(TEAM))
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: only an unfenced main-owned save reads the runtime; every write here is fenced.
    registerSessionHandlers(store, {} as OrcaRuntimeService)
    const invoke = (channel: string, ...args: unknown[]) => handlers.get(channel)!({}, ...args)

    expect(await invoke('session:list-host-ids')).toEqual(['local'])
    expect(await invoke('session:get', TEAM)).toEqual(getDefaultWorkspaceSession())
    expect(await invoke('session:set', getDefaultWorkspaceSession(), TEAM)).toEqual({
      status: 'skipped'
    })
    await invoke('session:patch', { tabGroups: {} }, TEAM)
    expect(await invoke('session:patch-entries', { tabGroups: {} }, TEAM)).toEqual({
      status: 'skipped'
    })
    expect(store.getWorkspaceSession(TEAM)).toEqual(team)
  })

  it("stays behind when the profile's sessions migrate to karasd", async () => {
    const store = await storeWithTeammateTab()
    const state = {
      workspaceSession: store.getWorkspaceSession('local'),
      workspaceSessionsByHostId: { [TEAM]: store.getWorkspaceSession(TEAM) }
    }
    expect(sessionPartitions(state, 'local').map(([hostId]) => hostId)).toEqual(['local'])
  })

  it('keeps its workspaces through the load purge: no repo catalog proves one gone', async () => {
    const store = await storeWithTeammateTab()
    store.flush()
    dropInvalidWorkspaceLayoutsAtLoad(store, readDataFile())
    expect(store.getWorkspaceSession(TEAM).unifiedTabs?.[K]).toHaveLength(1)
  })

  it('removes a teammate’s workspace from its partition alone', async () => {
    const store = await storeWithTeammateTab()
    const local = structuredClone(store.getWorkspaceSession('local'))
    // A person's workspace runs on this machine; removal finds its partition from the key.
    store.removeWorkspaceSessionStateForWorktree(hostWorktreeTarget({ id: K, hostId: 'local' }))
    expect(store.getWorkspaceSession(TEAM).unifiedTabs?.[K] ?? []).toEqual([])
    expect(store.getWorkspaceSession('local')).toEqual(local)
  })

  it('moves a pane in a teammate’s terminal to a new tab, and hydrates their terminals', async () => {
    const store = createStore()
    const [tabId, leafId, newLeafId] = [randomUUID(), randomUUID(), randomUUID()]
    const commands = [
      { type: 'createTerminalTab', workspace: K, tabId, leafId },
      { type: 'splitPane', workspace: K, tabId, leafId, direction: 'vertical', newLeafId }
    ] as const
    for (const command of commands) {
      expect(await store.applyLayoutCommand(command, [TEAM])).toMatchObject({ ok: true })
    }
    const controller = new RuntimeWorkspaceSessionController({
      getStore: () => store,
      hasRuntimeOwnedPtyCandidate: () => true
    })
    expect(controller.getHydrationTargets(true).get(K)).toEqual(store.getWorkspaceSession(TEAM))

    const moved = await store.moveTerminalLeafToNewTab({
      worktreeId: K,
      sourceTabId: tabId,
      targetTabId: randomUUID(),
      leafId: newLeafId,
      ptyId: null
    })
    expect(moved).toMatchObject({ status: 'moved' })
  })
})
