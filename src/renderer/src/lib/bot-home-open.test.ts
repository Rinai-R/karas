// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAppStore } from '@/store'
import { makeFolderWorkspace } from '@/store/folder-workspaces/folder-workspace.test-fixture'
import { makeTab } from '@/store/terminals/testing/terminal-tab.test-fixture'
import {
  readNativeChatDraftCache,
  writeNativeChatDraftCache
} from '@/components/native-chat/drafts/native-chat-draft-views'
import { saveBotHomeChange } from '@/components/bots/BotSurfaceConfirmation'
import {
  botHomeActivity,
  botHomeUnread,
  terminalHomeActivity
} from '@/components/bots/bot-terminal-status'
import { makeTestBot } from '../../../shared/bots/bot.test-fixture'
import { publishBots, readHostBots } from './bot-catalog-snapshot'
import { openBotHomeTab, openBotWorkspace } from './bot-home-open'
import { createBot } from './bot-catalog'
import { setWindowOwnershipSnapshot } from './workspace/ownership/window-ownership-client'

const rpc = vi.hoisted(() =>
  vi.fn<(host: unknown, method: string, params?: unknown) => Promise<unknown>>()
)
vi.mock('@/runtime/rpc/calls/runtime-rpc-call', () => ({ callRuntimeRpc: rpc }))

const bot = makeTestBot({
  agent: 'claude',
  surface: 'tui',
  generation: 3,
  chatSessionId: 'old-chat'
})
const listing = { botTui: true, threadReplies: false, webhooks: false }
const worktreeId = 'folder:w1'
const tabId = 'home-terminal'
const paneKey = `${tabId}:0b6e2f1a-4c3d-4e5f-8a9b-1c2d3e4f5a6b`
const target = { surface: 'tui', worktreeId, paneKey, handle: 'host-handle', generation: 3 }

beforeEach(() => {
  setWindowOwnershipSnapshot({ claims: [], ownerByWorkspace: {} })
  useAppStore.setState(useAppStore.getInitialState(), true)
  useAppStore.setState({
    folderWorkspaces: [makeFolderWorkspace({ id: 'w1', projectGroupId: 'bots' })],
    tabsByWorktree: { [worktreeId]: [makeTab({ id: tabId, worktreeId, ptyId: 'pty-1' })] }
  })
  publishBots([bot], listing)
  rpc.mockReset()
})

afterEach(() => {
  writeNativeChatDraftCache(paneKey, '')
  publishBots([], { ...listing, botTui: false })
  useAppStore.setState(useAppStore.getInitialState(), true)
})

describe('terminal Home navigation', () => {
  it('reselects the bound tab over historical Chat and appends drafts without submitting them', async () => {
    rpc.mockImplementation(async (_, method) => {
      if (method === 'bots.list') {
        return { bots: [bot], ...listing }
      }
      if (method === 'bots.home.open') {
        return target
      }
      throw new Error(method)
    })
    useAppStore.getState().createUnifiedTab(worktreeId, 'agent-session', {
      entityId: 'old-chat',
      label: 'History',
      activate: true
    })
    expect(await openBotWorkspace(bot)).toBe(true)
    expect(useAppStore.getState().activeTabId).toBe(tabId)
    writeNativeChatDraftCache(paneKey, 'Existing draft')
    expect(await openBotHomeTab(bot, { draft: 'Review the changes' })).toBe(true)
    expect(readNativeChatDraftCache(paneKey)).toMatch(/Existing draft[\s\S]*Review the changes/)
    expect(useAppStore.getState().tabsByWorktree[worktreeId].map((tab) => tab.id)).toEqual([tabId])
    expect(rpc.mock.calls.some(([, method]) => method === 'bots.chat.open')).toBe(false)
  })

  it('waits for a background tab and never selects an unrelated terminal', async () => {
    const other = makeTab({ id: 'unrelated', worktreeId })
    useAppStore.setState({ tabsByWorktree: { [worktreeId]: [other] } })
    rpc.mockImplementation(async (_, method) => {
      if (method === 'bots.list') {
        return { bots: [bot], ...listing }
      }
      if (method === 'bots.home.open') {
        return target
      }
      throw new Error(method)
    })
    const opening = openBotHomeTab(bot, { draft: 'Keep this unsent' })
    await vi.waitFor(() => expect(useAppStore.getState().activeWorktreeId).toBe(worktreeId))
    expect(readNativeChatDraftCache(paneKey)).toBe('')
    useAppStore.setState({
      tabsByWorktree: { [worktreeId]: [other, makeTab({ id: tabId, worktreeId })] }
    })
    expect(await opening).toBe(true)
    expect(useAppStore.getState().activeTabId).toBe(tabId)
    expect(readNativeChatDraftCache(paneKey)).toBe('Keep this unsent')
  })

  it('discards a delayed terminal after a newer switch and never places its draft', async () => {
    const pending = Promise.withResolvers<typeof target>()
    rpc.mockReturnValueOnce(pending.promise)
    const opening = openBotHomeTab(bot, { draft: 'Private note' })
    publishBots([{ ...bot, generation: 4, surface: 'chat' }], listing)
    publishBots([bot], listing)
    expect(readHostBots('local')[0]?.surface).toBe('chat')
    pending.resolve(target)
    expect(await opening).toBe(false)
    expect(readNativeChatDraftCache(paneKey)).toBe('')
    expect(useAppStore.getState().activeWorktreeId).toBeNull()
  })

  it('fails closed on a refused terminal and on an old host that would strip the choice', async () => {
    rpc.mockRejectedValueOnce(new Error('permission denied'))
    await expect(openBotHomeTab(bot, { rpc: {} })).rejects.toThrow('permission denied')
    publishBots([], { ...listing, botTui: false })
    await expect(
      createBot('local', { name: 'Builder', agent: 'omp', surface: 'tui' })
    ).rejects.toThrow('bot_terminal_unavailable')
    expect(rpc.mock.calls.map(([, method]) => method)).toEqual(['bots.home.open'])
  })
})

describe('Home ownership', () => {
  it('keeps the terminal live on cancellation and never confirms a different generation', async () => {
    let generation = 3
    let closed = false
    rpc.mockImplementation(async (_, method, params) => {
      if (method === 'bots.list') {
        return { bots: [{ ...bot, generation }], ...listing }
      }
      if (method !== 'bots.update' || !params || typeof params !== 'object') {
        throw new Error(method)
      }
      if (!('confirmClose' in params) || !params.confirmClose) {
        throw new Error('close_required')
      }
      if (!('expectedGeneration' in params) || params.expectedGeneration !== generation) {
        throw new Error('conflict')
      }
      closed = true
      return { bot: { ...bot, surface: 'chat' } }
    })
    expect(await saveBotHomeChange(bot, { surface: 'chat' }, async () => false)).toBeNull()
    expect(readHostBots('local')[0]?.surface).toBe('tui')
    await expect(
      saveBotHomeChange(bot, { surface: 'chat' }, async () => {
        generation++
        return true
      })
    ).rejects.toThrow('conflict')
    expect(closed).toBe(false)
    expect(readHostBots('local')[0]?.generation).toBe(4)
  })

  it('keeps a pending acknowledgement visible after the terminal is read', () => {
    const state = { phase: 'busy', needsYou: false, unread: 2, lastActivityAt: 1 }
    const active = { ...bot, homeState: state }
    expect(botHomeActivity(active, 'inactive')).toBe('working')
    expect(botHomeUnread(active, false)).toBe(true)
    const seen = { ...bot, homeState: { ...state, phase: 'idle', needsYou: true, unread: 0 } }
    expect(botHomeUnread(seen, true)).toBe(false)
    expect(botHomeActivity(seen, 'working')).toBe('permission')
    expect(terminalHomeActivity(seen)).toBe('waiting')
    expect(terminalHomeActivity({ ...seen, surface: 'chat' })).toBeNull()
  })
})
