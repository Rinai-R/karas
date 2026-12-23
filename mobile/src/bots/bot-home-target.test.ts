import { describe, expect, it, vi } from 'vitest'
import { chatPaneKey } from '../../../src/shared/agent-session/view/chat-pane-address'
import { createFakeRpcClient } from '../mobile-web-shell/test-support/bridge-host-test-fakes'
import { scopeRpcClientToExecutionHost } from '../worktree/execution-hosts/execution-host-scoped-rpc-client'
import { resolveBotHome } from './bot-home-target'
import { saveBotSettings } from './bot-sheet-operations'
import { botHomeWorktreeId, hostBotsKey } from './host-bots-read'

const bot = { id: 'review', name: 'Review', folderWorkspaceId: 'folder' }
const server = 'runtime:build'
const key = hostBotsKey('paired', server)
const terminal = {
  surface: 'tui',
  worktreeId: 'remote-home',
  paneKey: 'pane-2',
  handle: 'live-terminal',
  generation: 3
}

function refusal(code: string, message: string) {
  return { id: 'reply', ok: false as const, error: { code, message } }
}

describe('opening a bot home', () => {
  it('uses the pane and worktree returned by the execution host after a switch', async () => {
    const paired = createFakeRpcClient()
    const scoped = scopeRpcClientToExecutionHost(paired, server)
    const opened = resolveBotHome(scoped, key, { ...bot, surface: 'chat', generation: 2 })
    const request = paired.requests[0]!
    expect(request.args).toEqual([
      'bots.home.open',
      { botId: bot.id, requestId: expect.any(String) },
      expect.objectContaining({ envelope: { executionHost: server }, failWhenDisconnected: true })
    ])
    request.resolve({ ok: true, id: 'reply', result: terminal })
    await expect(opened).resolves.toEqual({
      surface: 'tui',
      worktreeId: terminal.worktreeId,
      paneKey: terminal.paneKey
    })
  })

  it('uses the current Chat session when the terminal was closed elsewhere', async () => {
    const client = createFakeRpcClient()
    const opened = resolveBotHome(client, key, { ...bot, surface: 'tui', generation: 2 })
    client.requests[0]!.resolve({
      ok: true,
      id: 'reply',
      result: { surface: 'chat', generation: 3, sessionId: 'replacement' }
    })
    await expect(opened).resolves.toEqual({
      surface: 'chat',
      worktreeId: botHomeWorktreeId(bot),
      paneKey: chatPaneKey('replacement')
    })
  })

  it.each(['method_not_found', 'permission_denied'])(
    'never starts Chat for a refused terminal (%s)',
    async (code) => {
      const client = createFakeRpcClient()
      const opened = resolveBotHome(client, key, { ...bot, surface: 'tui' })
      client.requests[0]!.resolve(refusal(code, 'Unavailable'))
      await expect(opened).resolves.toEqual({
        refusal: expect.stringContaining(
          code === 'method_not_found' ? 'Update' : 'Allow terminal access'
        )
      })
      expect(client.requests).toHaveLength(1)
    }
  )

  it('only falls back to Chat for an old host without the Home method', async () => {
    const client = createFakeRpcClient()
    const opened = resolveBotHome(client, key, bot)
    client.requests[0]!.resolve(refusal('method_not_found', 'Unknown method'))
    await vi.waitFor(() => expect(client.requests[1]?.method).toBe('bots.chat.open'))
    client.requests[1]!.resolve({ id: 'chat', ok: true, result: { sessionId: 'legacy' } })
    await expect(opened).resolves.toMatchObject({ paneKey: chatPaneKey('legacy') })
  })

  it('leaves an unknown surface untouched', async () => {
    const client = createFakeRpcClient()
    await expect(resolveBotHome(client, key, { ...bot, surface: 'future' })).resolves.toEqual({
      refusal: expect.stringContaining('Update')
    })
    expect(client.requests).toHaveLength(0)
  })

  it('ignores replies from an older generation and from before a reconnect', async () => {
    let epoch = 1
    const client = createFakeRpcClient({ getGeneration: () => epoch })
    const older = resolveBotHome(client, key, { ...bot, generation: 4 })
    client.requests[0]!.resolve({ id: 'old', ok: true, result: terminal })
    await expect(older).resolves.toEqual({ superseded: true })
    const pending = resolveBotHome(client, key, bot)
    epoch += 1
    client.requests[1]!.resolve({ id: 'late', ok: true, result: terminal })
    await expect(pending).resolves.toEqual({ superseded: true })
  })
})

it('requires a separate approval and stops on a stale close confirmation', async () => {
  const client = createFakeRpcClient()
  const request = { botId: bot.id, updates: { surface: 'tui' as const } }
  const attempt = saveBotSettings(client, request)
  client.requests[0]!.resolve(refusal('invalid_argument', 'close_required'))
  await expect(attempt).resolves.toEqual({ kind: 'confirm' })
  expect(client.requests).toHaveLength(1)
  const approved = { ...request, confirmClose: true, expectedGeneration: 2 }
  const confirmed = saveBotSettings(client, approved)
  expect(client.requests[1]!.args[1]).toEqual(approved)
  client.requests[1]!.resolve(refusal('invalid_argument', 'conflict'))
  await expect(confirmed).resolves.toEqual({ kind: 'conflict' })
  expect(client.requests).toHaveLength(2)
})
