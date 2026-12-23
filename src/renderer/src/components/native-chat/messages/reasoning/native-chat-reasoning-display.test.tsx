// @vitest-environment happy-dom

import { cleanup, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { useAppStore } from '@/store/index'
import { getDefaultSettings } from '../../../../../../shared/orca-profiles/constants'
import type { AgentJournalRenderItem } from '../../../../../../shared/agent-session/journal/agent-session-journal-types'
import type { NativeChatMessage } from '../../../../../../shared/native-chat/native-chat-types'
import type { NativeChatReasoningDisplay } from '../../../../../../shared/native-chat/settings/native-chat-appearance-settings'
import { buildNativeChatTranscriptSlots } from '../../conversation/slots/native-chat-transcript-slots'
import { NativeChatMessageList } from '../../NativeChatMessageList'
import { NativeChatReasoningRow } from './NativeChatReasoningRow'

vi.mock('@/lib/window-activity/use-window-active', () => ({
  useWindowActive: (enabled: boolean) => enabled
}))

const initialSettings = useAppStore.getState().settings
afterEach(() => {
  cleanup()
  useAppStore.setState({ settings: initialSettings })
})

function choose(display: NativeChatReasoningDisplay | undefined): void {
  useAppStore.setState({
    settings: { ...getDefaultSettings('/tmp/reasoning'), nativeChatReasoningDisplay: display }
  })
}

function row(
  id: string,
  role: NativeChatMessage['role'],
  text: string,
  timestamp: number,
  state?: NativeChatMessage['state']
): NativeChatMessage {
  const blocks: NativeChatMessage['blocks'] = [{ type: 'text', text }]
  return { id, role, source: 'transcript', timestamp, blocks, ...(state ? { state } : {}) }
}

const ask = row('ask', 'user', 'Fix the parser.', 1)
const thought = row('thought', 'reasoning', 'The lexer drops the token.', 2, 'completed')
const reply = row('reply', 'assistant', 'Fixed.', 3)

it.each([
  [undefined, false],
  ['collapsed', false],
  ['expanded', true]
] as const)('draws finished reasoning for %s with its text open: %s', (display, open) => {
  choose(display)
  render(
    <NativeChatReasoningRow
      message={thought}
      markdown="The lexer drops the token."
      flowMode="recent"
    />
  )
  expect(screen.getByRole('button').getAttribute('aria-expanded')).toBe(String(open))
})

it.each([
  [false, ['ask', 'thought', 'reply'], true],
  [true, ['ask', 'reply'], false]
])('hiding reasoning (%s) leaves no gap and nothing to unfold', (hidesReasoning, ids, folds) => {
  const slots = (expanded: boolean) =>
    buildNativeChatTranscriptSlots({
      messages: [ask, thought, reply],
      turnKeys: ['ask', 'ask', 'ask'],
      liveTurnKey: undefined,
      receipts: new Map(),
      turnStatuses: {
        active: null,
        completedByTurn: { ask: { startedAt: 0, thinking: false, workedSeconds: 5 } }
      },
      turnDiffs: new Map(),
      expandedTurnKeys: new Set(expanded ? ['ask'] : []),
      isWorking: false,
      lifecycleWorking: false,
      hidesReasoning
    }).filter((slot) => slot.kind === 'message')
  expect(slots(true).map((slot) => slot.message.id)).toEqual(ids)
  expect(slots(false).some((slot) => slot.turnFolds)).toBe(folds)
})

it.each([
  ['collapsed', true],
  ['hidden', false]
] as const)('says the agent is thinking when %s, disclosing it: %s', (display, disclosed) => {
  choose(display)
  const live = row('live', 'reasoning', 'Checking the grammar.', 4, 'running')
  const item = (
    itemId: string,
    sequence: number,
    body: AgentJournalRenderItem['body']
  ): AgentJournalRenderItem => ({ itemId, sequence, revision: 1, observedAt: sequence, body })
  render(
    <TooltipProvider>
      <NativeChatMessageList
        session={{
          messages: [ask, live],
          agent: 'claude',
          sessionId: 's1',
          status: 'ready',
          readPhase: 'ready',
          hasMore: false,
          loadingEarlier: false,
          olderHistoryGeneration: 0,
          loadEarlier: async () => 'applied'
        }}
        isWorking
        expandSignal={false}
        journalItems={[
          item('ask', 1, { kind: 'message', role: 'user', blocks: ask.blocks }),
          item('turn', 2, {
            kind: 'status',
            text: '',
            turnLifecycle: { turnId: 't1', state: 'running', startedAt: 2 }
          }),
          item('live', 4, {
            kind: 'message',
            role: 'reasoning',
            state: 'running',
            blocks: live.blocks
          })
        ]}
        turnActivity={null}
      />
    </TooltipProvider>
  )
  const line = document.querySelector('[data-native-chat-turn-activity]')
  expect(line?.textContent).toBe('Thinking')
  expect(line?.querySelector('button') !== null).toBe(disclosed)
})
