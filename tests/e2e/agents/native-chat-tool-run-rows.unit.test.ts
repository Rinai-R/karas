import { expect, it } from 'vitest'
import { COPILOT_ACP_DIALECT } from '../../../src/main/acp/acp-dialects/copilot-dialect'
import { AcpTimelineTranslator } from '../../../src/main/acp/timeline/acp-timeline-translator'
import { createLegacyProviderTimelineIdentityScheme } from '../../../src/main/native-chat/agent-session-timeline/provider-timeline-identity'
import {
  ProviderTimelineRows,
  providerKey
} from '../../../src/main/native-chat/agent-session-timeline/provider-timeline-rows'
import { agentJournalItemForWire } from '../../../src/main/native-chat/agent-session-wire/publication/history/agent-session-item-wire-form'
import { buildNativeChatToolRunRows } from '../../../src/renderer/src/components/native-chat/tools/runs/native-chat-tool-run-rows'
import { itemBlocks } from '../../../src/shared/agent-session/view/structured-agent-session-item-blocks'

function translatedRows(name: string, kind: 'execute' | 'edit', rawInput: Record<string, string>) {
  const sessionId = 's'
  const translator = new AcpTimelineTranslator({ sessionId, dialect: COPILOT_ACP_DIALECT })
  translator.openPrompt('p', 1)
  const toolCallId = 'format'
  translator.notification(
    'session/update',
    {
      sessionId,
      update: {
        sessionUpdate: 'tool_call',
        toolCallId,
        title: name,
        name,
        kind,
        rawInput,
        status: 'in_progress'
      }
    },
    2
  )
  const events = translator.notification(
    'session/update',
    {
      sessionId,
      update: {
        sessionUpdate: 'tool_call_update',
        toolCallId,
        status: 'completed',
        content: [
          { type: 'content', content: { type: 'text', text: 'formatted two files' } },
          { type: 'diff', path: '/r/a.ts', oldText: 'old\n', newText: 'new\n' }
        ]
      }
    },
    3
  )
  const scheme = createLegacyProviderTimelineIdentityScheme({ agent: 'copilot', sessionId })
  const journal = new ProviderTimelineRows({ scheme, generation: 'g', namespace: sessionId })
  const blocks = events.flatMap((event, index) => {
    if (event.type !== 'item.close' && event.type !== 'item.update') {
      return []
    }
    const { itemId } = journal.item('item', providerKey(event.item), null)
    const { item } = agentJournalItemForWire({
      itemId,
      body: event.body,
      revision: 1,
      sequence: index + 1,
      observedAt: 3
    })
    return itemBlocks(item)?.blocks ?? []
  })
  return buildNativeChatToolRunRows({ blocks, headerBlocks: blocks })
}

it('renders Copilot ACP bash with stdout and a separate Diff', () => {
  expect(translatedRows('bash', 'execute', { command: 'npm run format' })).toMatchObject([
    {
      kind: 'line',
      block: { name: 'bash', state: 'completed', input: { command: 'npm run format' } },
      result: { output: 'formatted two files' }
    },
    {
      kind: 'edit',
      block: { name: 'Diff' },
      files: [{ path: '/r/a.ts', lines: [{ text: 'old' }, { text: 'new' }] }]
    }
  ])
})

it('renders a successful ACP edit with just its Diff', () => {
  const input = '@@:open /r/a.ts\n@@:find\nold\n@@:rep\nnew'
  expect(translatedRows('edit', 'edit', { input })).toMatchObject([
    { kind: 'edit', block: { name: 'Diff' }, files: [{ path: '/r/a.ts' }] }
  ])
})
