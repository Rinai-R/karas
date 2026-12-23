import { act, create, type ReactTestRenderer } from 'react-test-renderer'
import { expect, it, onTestFinished, vi } from 'vitest'
import { createFakeRpcClient } from '../mobile-web-shell/test-support/bridge-host-test-fakes'
import { phoneBotSchema } from './host-bots-operations'
import { useBotSettingsSave } from './use-bot-settings-save'

vi.mock('../host-update-notice/HostUpdateNotice', () => ({
  useHostUpdateToast: () => ({ message: 'Update' })
}))
vi.mock('./host-bot-store', () => ({ useHostBotsEntry: () => ({ botTui: true }) }))

it('leaves Chat in place on cancel and never confirms a newer generation', async () => {
  const client = createFakeRpcClient()
  const applyBot = vi.fn()
  const refresh = vi.fn()
  const showToast = vi.fn()
  let save: () => Promise<boolean>
  let confirmClose: () => void
  let cancelClose: () => void
  let confirming = false
  function Harness({ generation }: { generation: number }) {
    const bot = phoneBotSchema.parse({
      id: 'bot',
      name: 'Review',
      folder: 'review',
      folderWorkspaceId: 'fw',
      agent: 'claude',
      avatar: null,
      paused: false,
      surface: 'chat',
      generation,
      notifications: { needsPermission: false, taskComplete: false, couldNotFinish: false },
      members: [],
      slack: null,
      linear: null,
      github: null,
      google: false
    })
    const edit = useBotSettingsSave({
      client,
      showToast,
      hostName: 'Computer',
      online: true,
      routeBot: {
        bot,
        avatar: { kind: 'text', text: 'R' },
        activity: null,
        listStatus: null,
        needsYou: 0,
        reads: 0,
        itemReads: 0,
        hostKey: 'paired',
        applyBot,
        refresh
      }
    })
    save = () => edit.save({ surface: 'tui' })
    confirmClose = edit.confirmClose
    cancelClose = edit.cancelClose
    confirming = !!edit.pendingClose
    return null
  }
  let tree!: ReactTestRenderer
  act(() => {
    tree = create(<Harness generation={2} />)
  })
  onTestFinished(() => {
    act(() => tree.unmount())
  })
  async function requestSwitch() {
    await act(async () => {
      const pending = save()
      client.requests.at(-1)!.resolve({
        id: 'request',
        ok: false,
        error: { code: 'invalid_argument', message: 'close_required' }
      })
      await pending
    })
    expect(confirming).toBe(true)
  }
  await requestSwitch()
  act(() => cancelClose())
  expect(confirming).toBe(false)
  expect(client.requests).toHaveLength(1)
  expect(applyBot).not.toHaveBeenCalled()

  await requestSwitch()
  act(() => tree.update(<Harness generation={3} />))
  await act(async () => {
    confirmClose()
    const request = client.requests[2]!
    expect(request.args[1]).toEqual({
      botId: 'bot',
      updates: { surface: 'tui' },
      confirmClose: true,
      expectedGeneration: 2
    })
    request.resolve({
      id: 'confirmation',
      ok: false,
      error: { code: 'invalid_argument', message: 'conflict' }
    })
  })
  expect(confirming).toBe(false)
  expect(applyBot).not.toHaveBeenCalled()
  expect(refresh).toHaveBeenCalledOnce()
  expect(showToast).toHaveBeenCalledWith(expect.stringContaining('changed'), 3000)
})
