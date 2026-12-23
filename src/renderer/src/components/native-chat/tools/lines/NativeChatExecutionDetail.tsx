import type { NativeChatToolResultBlock } from '../../../../../../shared/native-chat/native-chat-types'
import type { CodeExecution } from '../../../../../../shared/native-chat/tools/native-chat-code-execution'
import { NativeChatHighlightedCode } from '../../markdown/code/NativeChatHighlightedCode'
import { NativeChatToolOutput } from './NativeChatToolOutput'

export function NativeChatExecutionDetail({
  execution,
  body
}: {
  execution: CodeExecution
  body?: NativeChatToolResultBlock
}): React.JSX.Element {
  return (
    <div className="min-w-0 divide-y divide-chat-code-border/60">
      {execution.code && (
        <pre
          data-testid="native-chat-execution-code"
          data-native-chat-code-content
          className="max-h-96 overflow-auto px-2 py-1.5 font-mono text-chat-code leading-relaxed whitespace-pre text-chat-foreground scrollbar-sleek"
        >
          <NativeChatHighlightedCode code={execution.code} language={execution.language} />
        </pre>
      )}
      {body && (
        <div
          data-testid="native-chat-execution-output"
          className="min-w-0 empty:hidden [&_pre:not(.text-destructive)]:text-chat-foreground-faint"
        >
          <NativeChatToolOutput body={body} embedded execution={execution} />
        </div>
      )}
    </div>
  )
}
