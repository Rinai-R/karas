import { expect, it } from 'vitest'
import type { AutomationRun } from '../../shared/automations/history/automation-run'
import { folderWorkspaceKey } from '../../shared/workspace/identity/workspace-scope'
import { botChatInputsKey, type BotChatBaseChat, type BotChatInputs } from './bot-chat-tree-base'
import { overlayBotChats } from './bot-chat-tree-overlay'
import { makeTestBot } from './bot.test-fixture'

function makeRun(
  id: string,
  session: Partial<Pick<AutomationRun, 'chatSessionId' | 'terminalPaneKey'>> = {}
): AutomationRun {
  return {
    id,
    automationId: 'auto-1',
    title: 'Run',
    scheduledFor: 1_000,
    status: 'skipped_precheck',
    trigger: 'scheduled',
    workspaceId: null,
    sessionKind: 'chat',
    chatSessionId: null,
    terminalSessionId: null,
    terminalPaneKey: null,
    terminalPtyId: null,
    outputSnapshot: null,
    precheckResult: null,
    usage: null,
    error: null,
    startedAt: 1_000,
    dispatchedAt: null,
    createdAt: 1_000,
    ...session
  }
}

it('keys a bot chat base on the runs that have a chat or a pane, and on no other run', () => {
  const bot = makeTestBot({ id: 'bot-1' })
  const keyOf = (runs: AutomationRun[]): string => {
    const inputs: BotChatInputs = {
      bot,
      workspaceId: folderWorkspaceKey(bot.folderWorkspaceId),
      links: [],
      automationById: new Map(),
      runs
    }
    return botChatInputsKey(inputs)
  }
  const skipped = [makeRun('run-skip-1'), makeRun('run-skip-2')]

  expect(keyOf(skipped)).toBe(keyOf([]))
  expect(keyOf([...skipped, makeRun('run-chat-1', { chatSessionId: 'session-1' })])).not.toBe(
    keyOf([])
  )
  expect(keyOf([...skipped, makeRun('run-pane-1', { terminalPaneKey: 'tab-1:leaf-1' })])).not.toBe(
    keyOf([])
  )
  // A skipped run that later gets a chat must rebuild the base.
  expect(keyOf([makeRun('run-skip-1', { chatSessionId: 'session-1' })])).not.toBe(keyOf(skipped))
})

it('leaves only the empty side chat’s default title for the client to localize', () => {
  const bot = makeTestBot()
  const side: BotChatBaseChat = {
    chatId: 'blank',
    title: 'Codex Chat',
    paneKey: 'pane',
    origin: 'side',
    empty: true,
    home: false,
    closed: false,
    lastActiveAt: 0
  }
  const tabTitles = new Map([
    ['blank', 'Codex Chat'],
    ['renamed', 'Release notes'],
    ['started', 'Codex Chat']
  ])
  const chats = overlayBotChats(
    [side, { ...side, chatId: 'renamed' }, { ...side, chatId: 'started', empty: false }],
    {
      bot,
      workspaceId: folderWorkspaceKey(bot.folderWorkspaceId),
      links: [],
      automationById: new Map(),
      runs: []
    },
    {
      rowByPaneKey: new Map(),
      readVerdicts: undefined,
      tabTitles,
      tabbed: new Set(tabTitles.keys()),
      unseen: new Set()
    }
  )
  expect(chats.map((chat) => chat.title)).toEqual(['', 'Release notes', 'Codex Chat'])
})
