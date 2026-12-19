// @vitest-environment happy-dom
import { cleanup, render } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import * as boundary from '../../messages/rows/NativeChatTranscriptRowBoundary'
import type { NativeChatTranscriptSlot } from '../../conversation/slots/native-chat-transcript-slots'
import { useNativeChatTranscriptRowContext } from '../../conversation/slots/use-native-chat-transcript-row-context'
import { NativeChatWaitingTranscriptItems } from './NativeChatTranscriptItems'

const rows: NativeChatTranscriptSlot[] = Array.from({ length: 24 }, (_, i) => ({
  kind: 'message',
  message: { id: `row-${i}`, role: 'assistant', source: 'transcript', timestamp: i, blocks: [] },
  turnKey: `turn-${i}`,
  activeTurnIsWorking: i === 23,
  trailingRun: false,
  receipt: undefined,
  status: { startedAt: null, thinking: false, workedSeconds: i === 23 ? null : 10 },
  folded: false,
  drawsMessage: false,
  turnFolds: false,
  turnDiff: undefined,
  estimatedHeight: 24
}))
const options: Parameters<typeof useNativeChatTranscriptRowContext>[0] = {
  session: { agent: 'pi', sessionId: 'chat' },
  hostWork: undefined,
  expandSignal: false,
  revealedDiff: null,
  taskListPredecessors: new Map(),
  expandedTurnIds: new Set(),
  onToggleExpandedTurn: vi.fn(),
  onScrollMessageToTop: vi.fn(),
  onRevealDiff: vi.fn()
}
const reading = (tokensPerSecond: number) => ({
  tokensPerSecond,
  outputTokens: 100,
  durationSeconds: 1,
  estimated: false,
  live: true
})
const byTurnKey = new Map([['turn-0', reading(12)]])
function Transcript({ rate }: { rate: number }) {
  const tps = { current: reading(rate), byTurnKey }
  const context = useNativeChatTranscriptRowContext(options)
  return (
    <NativeChatWaitingTranscriptItems slots={rows} context={context} tps={tps} agentMail={false} />
  )
}

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

it('updates the live rate without rendering settled rows again', () => {
  const draws = vi.spyOn(boundary, 'NativeChatTranscriptRowBoundary')
  const { container, rerender } = render(<Transcript rate={17} />)
  expect(container.textContent).toContain('17 tok/s')
  draws.mockClear()
  rerender(<Transcript rate={31} />)
  expect(container.textContent).toContain('31 tok/s')
  expect(container.textContent).toContain('12 tok/s')
  expect(draws).toHaveBeenCalledTimes(1)
})
