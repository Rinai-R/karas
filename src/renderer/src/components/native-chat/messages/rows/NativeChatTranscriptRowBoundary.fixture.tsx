import { defineFixture } from '../../../../component-fixtures/component-fixture'
import { RecoverableRenderErrorBoundary } from '../../../error-boundaries/RecoverableRenderErrorBoundary'
import type { NativeChatTranscriptSlot } from '../../conversation/slots/native-chat-transcript-slots'
import { NativeChatTranscriptRowBoundary } from './NativeChatTranscriptRowBoundary'

function Broken(): React.JSX.Element {
  throw new ReferenceError('NativeChatPlainDiffBody is not defined')
}

const slot = {
  kind: 'message',
  message: { id: 'broken-row', role: 'assistant', journalRevision: 1 }
} as unknown as NativeChatTranscriptSlot

/** A row that throws while drawing stays a one-line notice between its neighbours. */
export const brokenRow = defineFixture({
  width: 640,
  render: () => (
    <div className="native-chat-appearance flex flex-col gap-2 p-4 text-sm text-chat-foreground">
      <p>The row above drew fine.</p>
      <NativeChatTranscriptRowBoundary slot={slot}>
        <Broken />
      </NativeChatTranscriptRowBoundary>
      <p>The row below drew fine.</p>
    </div>
  )
})

/** A whole surface that fails to draw. */
export const brokenSurface = defineFixture({
  width: 720,
  render: () => (
    <div className="h-80">
      <RecoverableRenderErrorBoundary
        boundaryId="fixture.surface"
        surface="terminal-workbench"
        reportAsCrash={false}
        title="This workspace couldn’t be shown"
        description="A panel in it failed to draw. Retry to load it again."
      >
        <Broken />
      </RecoverableRenderErrorBoundary>
    </div>
  )
})
