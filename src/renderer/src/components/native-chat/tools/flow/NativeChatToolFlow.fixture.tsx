import { defineFixture } from '../../../../component-fixtures/component-fixture'
import type { NativeChatMessage } from '../../../../../../shared/native-chat/native-chat-types'
import { editFilesFromPatchText } from '../../../../../../shared/native-chat/tools/native-chat-edit-patch-files'
import { NativeChatUserMessageRow } from '../../messages/rows/NativeChatUserMessageRow'
import { NativeChatReasoningRow } from '../../messages/reasoning/NativeChatReasoningRow'
import { NativeChatWorkingStatus } from '../../conversation/turns/NativeChatWorkingStatus'
import { NativeChatDiffCard } from '../diffs/NativeChatDiffCard'
import { NativeChatToolLine } from '../lines/NativeChatToolLine'
import { NativeChatTpsBadge } from '../../usage/NativeChatTpsBadge'

const longStdout = Array.from(
  { length: 30 },
  (_, index) =>
    `  ✓ src/renderer/src/components/native-chat/case-${String(index + 1).padStart(2, '0')}.test.ts (${12 + index}ms)`
).join('\n')

const readOutput = [
  '   18→export function resolveFlowMode(value: unknown): ToolFlowMode {',
  "   19→  if (value === 'expanded' || value === 'running' || value === 'compact') {",
  '   20→    return value',
  '   21→  }',
  "   22→  return 'recent'",
  '   23→}'
].join('\n')

const editFile = editFilesFromPatchText(
  [
    '--- a/src/renderer/src/components/native-chat/tools/diffs/NativeChatDiffCardBody.tsx',
    '+++ b/src/renderer/src/components/native-chat/tools/diffs/NativeChatDiffCardBody.tsx',
    '@@ -14,7 +14,7 @@ const DIFF_OPTIONS = {',
    '   ...NATIVE_CHAT_DIFF_RENDER_OPTIONS,',
    "   diffStyle: 'unified',",
    "-  overflow: 'wrap',",
    "+  overflow: 'scroll',",
    '   disableFileHeader: true,',
    "   hunkSeparators: 'simple',",
    "   diffIndicators: 'classic', // keep long aligned lines scrolling horizontally instead of wrapping"
  ].join('\n'),
  'src/renderer/src/components/native-chat/tools/diffs/NativeChatDiffCardBody.tsx'
)![0]!

const userMessage: NativeChatMessage = {
  id: 'fixture-user-1',
  role: 'user',
  source: 'transcript',
  timestamp: 1_700_000_000_000,
  blocks: [
    {
      type: 'text',
      text: 'Apply the always-expanded tool flow to the native-chat renderer, align diff rows, and show TPS.'
    }
  ]
}

const reasoningMessage: NativeChatMessage = {
  id: 'fixture-reasoning-1',
  role: 'reasoning',
  source: 'transcript',
  timestamp: 1_700_000_001_000,
  completedAt: 1_700_000_004_000,
  state: 'completed',
  blocks: [
    {
      type: 'text',
      text: 'Checking the diff overflow behavior and slot fold pipeline before switching the renderer default to expanded flow cards.'
    }
  ]
}

const settledTps = {
  tokensPerSecond: 68,
  outputTokens: 952,
  durationSeconds: 14,
  estimated: false,
  live: false
}

const liveTps = {
  tokensPerSecond: 54,
  outputTokens: 216,
  durationSeconds: 4,
  estimated: true,
  live: true
}

function FlowScene(): React.JSX.Element {
  return (
    <div className="native-chat-appearance flex flex-col gap-3 bg-chat-pane p-4 text-chat-foreground">
      <NativeChatUserMessageRow
        message={userMessage}
        markdown="Apply the always-expanded tool flow to the native-chat renderer, align diff rows, and show TPS."
        prose={userMessage.blocks}
        rowRef={{ current: null }}
        onRefolded={() => {}}
      />
      <NativeChatWorkingStatus startedAt={0} workedSeconds={14} tps={settledTps} />
      <NativeChatReasoningRow
        message={reasoningMessage}
        markdown="Checking the diff overflow behavior and slot fold pipeline before switching the renderer default to expanded flow cards."
        flowMode="expanded"
        initialOpen
      />
      <NativeChatToolLine
        flowMode="expanded"
        initialOpen
        block={{
          type: 'tool-call',
          name: 'Read',
          callId: 'read-1',
          state: 'completed',
          durationMs: 42,
          input: {
            file_path: '/repo/src/renderer/src/components/native-chat/tools/flow/mode.ts',
            start_line: 18,
            end_line: 23
          }
        }}
        result={{ type: 'tool-result', callId: 'read-1', output: readOutput, isError: false }}
      />
      <NativeChatToolLine
        flowMode="expanded"
        initialOpen
        block={{
          type: 'tool-call',
          name: 'Bash',
          callId: 'bash-ok',
          state: 'completed',
          exitCode: 0,
          durationMs: 1840,
          input: {
            command: 'pnpm test src/renderer/src/components/native-chat/tools/flow --maxWorkers=2',
            workdir: '/Users/rinai/project/oss/Rinai-R__karas'
          }
        }}
        result={{ type: 'tool-result', callId: 'bash-ok', output: longStdout, isError: false }}
      />
    </div>
  )
}

function EditAndFailureScene(): React.JSX.Element {
  return (
    <div className="native-chat-appearance flex flex-col gap-3 bg-chat-pane p-4 text-chat-foreground">
      <NativeChatToolLine
        flowMode="expanded"
        initialOpen
        block={{
          type: 'tool-call',
          name: 'Bash',
          callId: 'bash-fail',
          state: 'failed',
          exitCode: 1,
          durationMs: 310,
          input: { command: 'rg --no-such-flag flow src/renderer' }
        }}
        result={{
          type: 'tool-result',
          callId: 'bash-fail',
          output: "rg: unrecognized flag --no-such-flag\nTry 'rg --help' for more information.",
          isError: true
        }}
      />
      <NativeChatToolLine
        flowMode="expanded"
        initialOpen
        block={{
          type: 'tool-call',
          name: 'Bash',
          callId: 'bash-run',
          state: 'running',
          input: {
            command: 'pnpm tc:web',
            workdir: '/Users/rinai/project/oss/Rinai-R__karas'
          }
        }}
      />
      <NativeChatDiffCard file={editFile} flowMode="expanded" initialOpen />
      <div className="flex items-center justify-end gap-2 border-t border-chat-code-border pt-2">
        <NativeChatTpsBadge reading={liveTps} />
        <NativeChatTpsBadge reading={settledTps} />
      </div>
    </div>
  )
}

async function waitForDiffHighlight(frame: HTMLElement): Promise<void> {
  const deadline = performance.now() + 5000
  while (performance.now() < deadline) {
    const host = frame.querySelector('diffs-container')
    if (host?.shadowRoot?.querySelector('[data-line] span[style]')) {
      return
    }
    await new Promise((resolve) => setTimeout(resolve, 50))
  }
  throw new Error('The diff flow card never highlighted')
}

export const expandedFlow = defineFixture({
  width: 680,
  render: () => <FlowScene />
})

export const editAndFailure = defineFixture({
  width: 680,
  render: () => <EditAndFailureScene />,
  interact: waitForDiffHighlight
})
