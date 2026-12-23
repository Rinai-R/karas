import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { botItemPaneKey } from '../../../src/shared/bots/bot-notification-pane-keys'
import { LOCAL_EXECUTION_HOST_ID } from '../../../src/shared/execution-host/execution-host'
import { createFakeRpcClient } from '../mobile-web-shell/test-support/bridge-host-test-fakes'
import { botHomeWorktreeId } from './host-bots-read'
import { useOpenBotHome, type OpenBotHome } from './use-open-bot-home'

const { openSession, alert, readItem } = vi.hoisted(() => ({
  openSession: vi.fn(),
  alert: vi.fn(),
  readItem: vi.fn()
}))
let client = createFakeRpcClient()
vi.mock('react-native', () => ({ Alert: { alert }, Platform: { OS: 'ios' } }))
vi.mock('../session/use-open-mobile-session', () => ({ useOpenMobileSession: () => openSession }))
vi.mock('../transport/connection/client-context', () => ({
  useRpcClientContext: () => ({ getAllClients: () => [{ hostId: 'paired', client }] })
}))
vi.mock('./items/bot-item-number-open', () => ({ readBotItemNumberTarget: readItem }))

const place = { pairedHostId: 'paired', executionHost: 'runtime:build' as const }
const bot = { id: 'review', name: 'Review', folderWorkspaceId: 'one', surface: 'tui' }
const result = {
  surface: 'tui',
  paneKey: 'live-pane',
  worktreeId: 'home',
  handle: 'pty',
  generation: 1
}
let open: OpenBotHome
let mounted: ReactTestRenderer
function Harness() {
  open = useOpenBotHome({ standalone: true })
  return null
}

beforeEach(() => {
  vi.clearAllMocks()
  client = createFakeRpcClient()
  act(() => {
    mounted = create(<Harness />)
  })
})
afterEach(() => {
  act(() => mounted.unmount())
})

it('carries a draft into the exact relayed pane without writing it to the terminal', async () => {
  const homeDraft = 'Check the diff\nthen report'
  open(place, bot, { homeDraft })
  await act(async () => client.requests[0]!.resolve({ id: '1', ok: true, result }))
  expect(openSession).toHaveBeenCalledWith({
    hostId: 'paired',
    executionHost: place.executionHost,
    name: bot.name,
    worktreeId: result.worktreeId,
    paneKey: result.paneKey,
    standalone: true,
    homeDraft
  })
  expect(client.requests.map((req) => req.method)).toEqual(['bots.home.open'])
})

it('resolves a fresh target after an offline retry and keeps a direct route local', async () => {
  client = createFakeRpcClient({ getState: () => 'disconnected' })
  open({ pairedHostId: place.pairedHostId, executionHost: LOCAL_EXECUTION_HOST_ID }, bot)
  expect(openSession).not.toHaveBeenCalled()
  expect(client.requests).toHaveLength(0)
  client = createFakeRpcClient()
  alert.mock.calls[0]![2][1].onPress()
  await act(async () => client.requests[0]!.resolve({ id: '1', ok: true, result }))
  expect(openSession).toHaveBeenCalledWith({
    hostId: 'paired',
    name: bot.name,
    worktreeId: 'home',
    paneKey: 'live-pane',
    standalone: true
  })
})

it('does not take focus back from a historical pane or a superseding navigation', async () => {
  open(place, bot)
  open(place, bot, { paneKey: 'history' })
  await act(async () => client.requests[0]!.resolve({ id: '1', ok: true, result }))
  let current = true
  open(place, bot, { current: () => current })
  current = false
  await act(async () => client.requests[1]!.resolve({ id: '2', ok: true, result }))
  expect(openSession).toHaveBeenCalledTimes(1)
  expect(openSession).toHaveBeenCalledWith(expect.objectContaining({ paneKey: 'history' }))
})

it('routes an item to its owning bot without launching either Home or delivering a draft', async () => {
  const panel = { ...bot, id: 'owner', name: 'Owner', folderWorkspaceId: 'two' }
  readItem.mockResolvedValueOnce({ kind: 'open', uid: 'item', panel })
  await act(async () => open(place, bot, { item: 42, hostBots: [panel], homeDraft: 'private' }))
  expect(openSession).toHaveBeenCalledWith({
    hostId: 'paired',
    executionHost: place.executionHost,
    name: panel.name,
    worktreeId: botHomeWorktreeId(panel),
    paneKey: botItemPaneKey('item'),
    standalone: true
  })
  expect(client.requests).toHaveLength(0)
})
