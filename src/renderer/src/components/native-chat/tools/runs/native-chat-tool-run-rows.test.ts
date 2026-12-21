import { expect, it } from 'vitest'
import { agentJournalItemKey } from '../../../../../../shared/agent-session/journal/agent-session-journal-item-key'
import type { NativeChatBlock } from '../../../../../../shared/native-chat/native-chat-types'
import { acpCompanionDiffKey } from '../../../../../../shared/native-chat/tools/native-chat-companion-diff'
import { buildNativeChatToolRunRows } from './native-chat-tool-run-rows'

const path = '/tmp/demo.txt'
const input = { input: `@@:open ${path}\n@@:find\nold\n@@:rep\nnew` }
const diffId = agentJournalItemKey({
  provider: 'legacy',
  agent: 'omp',
  sessionId: 's',
  recordId: `item:p:${encodeURIComponent(acpCompanionDiffKey('edit-1', path))}`
})

function editRows(callId: string, isError: boolean, patch: string) {
  const blocks: NativeChatBlock[] = [
    { type: 'tool-call', name: 'edit', callId, input, state: 'completed' },
    { type: 'tool-result', callId, output: isError ? 'permission denied' : 'ok', isError },
    { type: 'tool-call', name: 'Diff', callId: diffId, input: { path }, state: 'completed' },
    { type: 'tool-result', callId: diffId, output: patch }
  ]
  return buildNativeChatToolRunRows({ blocks, headerBlocks: blocks })
}

it('replaces only the matching successful OMP command with its rendered diff', () => {
  const patch = '@@ -1 +1 @@\n-old\n+new'
  expect(editRows('edit-1', false, patch)).toMatchObject([
    { kind: 'edit', files: [{ path, lines: [{ text: 'old' }, { text: 'new' }] }] }
  ])
  expect(editRows('edit-2', false, patch).map((row) => row.kind)).toEqual(['line', 'edit'])
  expect(editRows('edit-1', true, patch)[0]).toMatchObject({
    kind: 'line',
    result: { output: 'permission denied' }
  })
  expect(editRows('edit-1', false, 'unavailable')[0]).toMatchObject({
    kind: 'line',
    block: { name: 'edit' }
  })
})
