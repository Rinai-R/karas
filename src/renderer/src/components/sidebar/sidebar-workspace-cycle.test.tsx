// @vitest-environment happy-dom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { ConfirmationDialogContext } from '@/components/dismiss/confirmation/confirmation-dialog-context'
import { registerUnmountedWorkspaceCycleShortcutListener } from '@/hooks/app-commands/unmounted-workspace-cycle-shortcut'
import { publishBots } from '@/lib/bot-catalog-snapshot'
import { getShortcutPlatform } from '@/lib/keyboard/shortcut-platform'
import {
  setWindowOwnershipSnapshot,
  workspaceIdentityForRenderer
} from '@/lib/workspace/ownership/window-ownership-client'
import { useAppStore } from '@/store'
import { makeFolderWorkspace } from '@/store/folder-workspaces/folder-workspace.test-fixture'
import { makeWorktree } from '@/store/slices/worktrees/worktree.test-fixture'
import { makeTestBot } from '../../../../shared/bots/bot.test-fixture'
import { getDefaultSettings } from '../../../../shared/orca-profiles/constants'
import { folderWorkspaceKey } from '../../../../shared/workspace/identity/workspace-scope'
import Sidebar from './index'

beforeEach(() => registerUnmountedWorkspaceCycleShortcutListener())

afterEach(() => {
  cleanup()
  publishBots([])
  vi.unstubAllGlobals()
  setWindowOwnershipSnapshot({ claims: [], ownerByWorkspace: {} })
  useAppStore.setState(useAppStore.getInitialState(), true)
})

const home = (name: string) => folderWorkspaceKey(`home-${name}`)
const worktreeId = 'repo::/work'
const decline = async (): Promise<boolean> => false

async function renderSidebar(windowKind: 'main' | 'bot'): Promise<HTMLElement> {
  const bots = ['Beta', 'Paused', 'Alpha', 'Gamma'].map((name, sidebarOrder) =>
    makeTestBot({
      id: name,
      name,
      folder: name,
      folderWorkspaceId: `home-${name}`,
      chatSessionId: `chat-${name}`,
      paused: name === 'Paused',
      sidebarOrder
    })
  )
  const windowKey = 'bot-window'
  vi.stubGlobal('api', {
    gh: {},
    ui: { set: vi.fn(async () => undefined) },
    ownership: windowKind === 'bot' ? { windowKind, windowKey } : undefined,
    runtime: {
      call: async ({ method }: { method: string }) => {
        switch (method) {
          case 'bots.list':
            return { ok: true, result: { bots } }
          case 'bots.groups.list':
            return { ok: true, result: { groups: [] } }
          case 'bots.chatTree':
            return { ok: true, result: { chats: [], workspaceChats: {} } }
          case 'topic.list':
            return { ok: true, result: [] }
          default:
            throw new Error(`Unexpected runtime call ${method}`)
        }
      }
    }
  })
  const worktree = makeWorktree({
    id: worktreeId,
    repoId: 'repo',
    path: '/work',
    hostId: 'local'
  })
  if (windowKind === 'bot') {
    worktree.botOwner = { installationId: 'fixture', botId: 'Beta', how: 'created' }
    setWindowOwnershipSnapshot({
      claims: [
        {
          windowKey,
          windowNumber: 2,
          claims: [{ kind: 'bot', hostId: 'local', homeWorkspaceKey: home('Beta'), botId: 'Beta' }]
        }
      ],
      ownerByWorkspace: {
        [workspaceIdentityForRenderer(home('Beta'), 'local')]: windowKey,
        [workspaceIdentityForRenderer(worktreeId, 'local')]: windowKey
      }
    })
  }
  useAppStore.setState({
    settings: { ...getDefaultSettings('/fixture'), experimentalAppRail: false, botsEnabled: true },
    sidebarOpen: true,
    ownLineageInstallationId: 'fixture',
    botSidebarView: { ...useAppStore.getState().botSidebarView, hidePausedBots: true },
    repos: [{ id: 'repo', path: '/repo', displayName: 'Project', badgeColor: '#666', addedAt: 1 }],
    worktreesByRepo: { repo: [worktree] },
    folderWorkspaces: bots.map((bot) =>
      makeFolderWorkspace({
        id: bot.folderWorkspaceId,
        name: bot.name,
        projectGroupId: 'bots',
        folderPath: `/bots/${bot.folder}`,
        executionHostId: bot.hostId
      })
    ),
    activeView: 'terminal',
    activeWorkspaceKey: home('Beta'),
    activeWorktreeId: null,
    activeWorkspaceExecutionHostId: 'local'
  })
  publishBots(bots)
  for (const bot of bots) {
    useAppStore.getState().createUnifiedTab(home(bot.name), 'agent-session', {
      entityId: `chat-${bot.name}`,
      label: bot.name,
      activate: true
    })
  }
  const { container } = render(
    <ConfirmationDialogContext.Provider value={decline}>
      <Sidebar
        worktreeScrollOffsetRef={{ current: 0 }}
        worktreeScrollAnchorRef={{ current: null }}
      />
    </ConfirmationDialogContext.Provider>
  )
  await act(() => vi.dynamicImportSettled())
  return container
}

function cycle(key: 'ArrowDown' | 'ArrowUp', expected: string): void {
  const mac = getShortcutPlatform() === 'darwin'
  fireEvent.keyDown(document.activeElement ?? document.body, {
    key,
    code: key,
    metaKey: mac,
    ctrlKey: !mac,
    shiftKey: true
  })
  expect(useAppStore.getState().activeWorktreeId).toBe(expected)
}

it('cycles only visible bots in both directions until Projects is shown', async () => {
  const container = await renderSidebar('main')
  const rows = container.querySelectorAll('[data-bot-sidebar-entry]')
  expect(Array.from(rows, (row) => row.getAttribute('data-bot-sidebar-entry'))).toEqual([
    'local/Beta',
    'local/Alpha',
    'local/Gamma'
  ])
  screen.getByRole('button', { name: 'More' }).focus()
  cycle('ArrowDown', home('Alpha'))
  cycle('ArrowDown', home('Gamma'))
  cycle('ArrowDown', home('Beta'))
  cycle('ArrowUp', home('Gamma'))
  cycle('ArrowUp', home('Alpha'))
  cycle('ArrowUp', home('Beta'))

  act(() => useAppStore.getState().setBotSidebarView({ hideProjectsSection: false }))
  cycle('ArrowUp', worktreeId)
  cycle('ArrowDown', home('Beta'))
})

it('still cycles through the claimed bot’s worker in a bot window', async () => {
  await renderSidebar('bot')
  cycle('ArrowDown', worktreeId)
  cycle('ArrowUp', home('Beta'))
})
