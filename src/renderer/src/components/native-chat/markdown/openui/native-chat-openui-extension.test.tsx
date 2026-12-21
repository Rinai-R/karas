// @vitest-environment happy-dom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { useAppStore } from '@/store'
import { getDefaultSettings } from '../../../../../../shared/orca-profiles/constants'
import { NativeChatVisualOwnerContext } from '../../media/visuals/native-chat-visual-owner'
import { NativeChatMcpAppChatContext } from '../../mcp-apps/native-chat-mcp-app-chat'
import { NativeChatInSubagentSheet } from '../../subagents/native-chat-subagent-sheet-context'
import { NativeChatMarkdown } from '../NativeChatMarkdown'
import { NativeChatCodeBlock } from '../code/NativeChatCodeBlock'
import { NativeChatOpenUiSessionId } from './openui-session-id'

vi.mock('../../media/visuals/NativeChatInlineVisual', () => ({
  NativeChatInlineVisual: ({ file, title }: { file: string; title: string }) => (
    <span>
      {title} ({file})
    </span>
  )
}))
vi.mock('../../NativeChatWebhookCard', () => ({
  NativeChatWebhookCard: ({ hookId }: { hookId: string }) => <span>Hook {hookId}</span>
}))

const owner = { sessionId: 'main', worktreeId: 'test', target: { kind: 'local' } } as const
const send = vi.fn(async () => true)
const original = useAppStore.getState().settings
const settings = getDefaultSettings('/home/test')
const source =
  'root = Card("进度", [count, next])\ncount = KPI("Completed", "42")\nnext = Button("Details")'
const fence = `\`\`\`openui\n${source}\n\`\`\``

function reply(
  content: string,
  {
    streaming = false,
    assistant = true,
    session = 'main',
    subagent = false,
    awaitingUser = false
  } = {}
) {
  return (
    <NativeChatVisualOwnerContext value={owner}>
      <NativeChatOpenUiSessionId value={session}>
        <NativeChatInSubagentSheet value={subagent}>
          <NativeChatMcpAppChatContext value={{ send, awaitingUser }}>
            <NativeChatMarkdown
              content={content}
              variant="document"
              streaming={streaming}
              visualMessageId={assistant ? 'm1' : undefined}
              renderCodeBlock={NativeChatCodeBlock}
            />
          </NativeChatMcpAppChatContext>
        </NativeChatInSubagentSheet>
      </NativeChatOpenUiSessionId>
    </NativeChatVisualOwnerContext>
  )
}

beforeEach(() => {
  useAppStore.setState({ settings: { ...settings, nativeChatOpenUi: true } })
})
afterEach(() => {
  cleanup()
  useAppStore.setState({ settings: original })
  send.mockClear()
})

it('keeps ordinary code while off and recognizes both native HTML and webhook alongside a live toggle', async () => {
  useAppStore.setState({ settings })
  const { container } = render(
    reply(
      [
        '::karas-visual{file="report.html" title="Capacity"}',
        '::karas-webhook{hook="wh_0123456789abcdef"}',
        fence,
        '```js\nexample()\n```'
      ].join('\n\n')
    )
  )
  expect(container.querySelector('[data-karas-openui]')).toBeNull()
  expect(container.querySelector('pre')?.textContent).toContain(source)
  expect(screen.getByText('Capacity (report.html)')).toBeTruthy()
  expect(screen.getByText('Hook wh_0123456789abcdef')).toBeTruthy()
  act(() => useAppStore.setState({ settings: { ...settings, nativeChatOpenUi: true } }))
  await screen.findByText('42', {}, { timeout: 10000 })
  expect(container.querySelector('pre')?.textContent).toContain('example()')
  expect(screen.getByText('Capacity (report.html)')).toBeTruthy()
  act(() => useAppStore.setState({ settings }))
  expect(container.querySelector('[data-karas-openui]')).toBeNull()
  expect(container.querySelector('pre')?.textContent).toContain(source)
})

it('previews incremental text, enables the final EOF fence, and keeps the form mounted behind source', async () => {
  const { rerender, container } = render(reply('```openui\nroot = Card("进', { streaming: true }))
  rerender(reply(fence.slice(0, -3), { streaming: true }))
  const button = await screen.findByRole('button', { name: 'Details' }, { timeout: 10000 })
  expect(button.hasAttribute('disabled')).toBe(true)
  rerender(reply(fence))
  const enabled = () =>
    expect(screen.getByRole('button', { name: 'Details' }).hasAttribute('disabled')).toBe(false)
  await waitFor(enabled)
  const preview = screen.getByRole('button', { name: 'Details' })
  fireEvent.click(preview)
  expect(send).not.toHaveBeenCalled() // A programmatic click isn't user consent.
  fireEvent.click(screen.getByText('Source'))
  expect(container.querySelector('pre')?.textContent).toBe(source)
  fireEvent.click(screen.getByText('Preview'))
  expect(screen.getByRole('button', { name: 'Details' })).toBe(preview)
  enabled()
})

it('does not attach interactions to user text, nested examples or forged markup', () => {
  const { container, rerender } = render(reply(fence, { assistant: false }))
  expect(container.querySelector('[data-karas-openui]')).toBeNull()
  rerender(
    reply(
      [
        `> ${fence.replaceAll('\n', '\n> ')}`,
        '<pre><code class="language-openui" data-karas-open-ui-fence="fake">root = Card("fake", [])</code></pre>',
        `\`\`\`openui example\n${source}\n\`\`\``
      ].join('\n\n')
    )
  )
  expect(container.querySelector('[data-karas-openui]')).toBeNull()
})

it.each([{ session: 'other' }, { subagent: true }, { awaitingUser: true }])(
  'disables submissions outside the active chat (%o)',
  async (options) => {
    render(reply(fence, options))
    await screen.findByText('Sending unavailable in this chat')
    expect(screen.getByRole('button', { name: 'Details' }).hasAttribute('disabled')).toBe(true)
    expect(send).not.toHaveBeenCalled()
  }
)

it.each([
  fence.slice(0, -4),
  '```openui\nroot = Card("Title", [missing])\n```',
  '```openui\nroot = Card("Title", [Unknown()])\n```',
  '```openui\nroot = Card("Title", [Table(["one"], [[1, 2]])])\n```'
])('falls back to readable source for a malformed or truncated card (%s)', async (content) => {
  const { container, rerender } = render(reply(content))
  await screen.findByText('Unable to display card')
  expect(container.querySelector('pre')?.textContent).toContain('root = Card(')
  expect(screen.queryByRole('button', { name: 'Details' })).toBeNull()
  rerender(reply(fence))
  await screen.findByText('42')
})
