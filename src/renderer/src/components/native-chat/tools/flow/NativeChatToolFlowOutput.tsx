import { useMemo, useState } from 'react'
import { cn } from '@/lib/class-names'
import { useTranslate } from '@/i18n/use-translate'
import { NativeChatHighlightedCode } from '../../markdown/code/NativeChatHighlightedCode'
import { NATIVE_CHAT_TOOL_OUTPUT_COPY } from '../../../../../../shared/native-chat/tools/native-chat-tool-output'
import {
  buildNumberedLines,
  detectOutputLanguage,
  parseReadToolOutput,
  splitElidedLines
} from './native-chat-tool-flow-format'

function CodeSegment({
  lines,
  lineNumbers,
  language,
  isError,
  scrollable
}: {
  lines: readonly string[]
  lineNumbers?: readonly number[]
  language: string | null
  isError: boolean
  scrollable: boolean
}): React.JSX.Element {
  const code = lines.join('\n')
  const content =
    language && !isError ? <NativeChatHighlightedCode code={code} language={language} /> : code
  if (lineNumbers) {
    return (
      <div
        className={cn(
          scrollable ? 'max-h-96 overflow-auto scrollbar-sleek' : 'overflow-x-auto scrollbar-sleek',
          isError && 'bg-destructive/5'
        )}
      >
        <div className="flex min-w-full w-max items-stretch">
          <div
            aria-hidden="true"
            className="shrink-0 select-none border-r border-chat-code-border/60 py-2 pl-2.5 pr-2.5 text-right font-mono text-chat-code leading-relaxed whitespace-pre tabular-nums text-chat-foreground-faint"
          >
            {lineNumbers.join('\n')}
          </div>
          <pre
            data-native-chat-code-content
            className={cn(
              'min-w-0 flex-1 px-3 py-2 font-mono text-chat-code leading-relaxed whitespace-pre',
              isError ? 'text-destructive' : 'text-chat-foreground'
            )}
          >
            {content}
          </pre>
        </div>
      </div>
    )
  }
  return (
    <pre
      data-native-chat-code-content
      className={cn(
        'px-3 py-2 font-mono text-chat-code leading-relaxed whitespace-pre',
        scrollable ? 'max-h-96 overflow-auto scrollbar-sleek' : 'overflow-x-auto scrollbar-sleek',
        isError ? 'bg-destructive/5 text-destructive' : 'text-chat-foreground'
      )}
    >
      {content}
    </pre>
  )
}

export function NativeChatToolFlowOutput({
  text,
  isError,
  filePath,
  startLine = 1,
  showLineNumbers = false,
  partial,
  clipped,
  loading,
  failed,
  onShowFull
}: {
  text: string
  isError: boolean
  filePath?: string | null
  startLine?: number
  showLineNumbers?: boolean
  partial: { shown: string; total: string } | null
  clipped: boolean
  loading: boolean
  failed: boolean
  onShowFull: () => void
}): React.JSX.Element {
  const t = useTranslate()
  const [showAllLines, setShowAllLines] = useState(false)
  const prepared = useMemo(() => {
    const parsed = showLineNumbers || filePath ? parseReadToolOutput(text) : null
    if (parsed) {
      const language = detectOutputLanguage(parsed.lines.join('\n'), filePath)
      return { lines: parsed.lines, lineNumbers: parsed.lineNumbers, language }
    }
    if (showLineNumbers) {
      const numbered = buildNumberedLines(text, startLine)
      const language = detectOutputLanguage(numbered.lines.join('\n'), filePath)
      return { lines: numbered.lines, lineNumbers: numbered.lineNumbers, language }
    }
    const rawLines = text.replace(/\r\n/g, '\n').split('\n')
    if (rawLines.length > 1 && rawLines.at(-1) === '') {
      rawLines.pop()
    }
    return {
      lines: rawLines,
      lineNumbers: undefined,
      language: detectOutputLanguage(text, filePath)
    }
  }, [filePath, showLineNumbers, startLine, text])

  const elided = useMemo(() => splitElidedLines(prepared.lines), [prepared.lines])
  const isElided = elided.elided && !showAllLines

  return (
    <div className="min-w-0">
      {isElided ? (
        <>
          <CodeSegment
            lines={elided.head}
            lineNumbers={prepared.lineNumbers?.slice(0, elided.head.length)}
            language={prepared.language}
            isError={isError}
            scrollable={false}
          />
          <button
            type="button"
            data-native-chat-tool-elide-toggle
            onClick={() => setShowAllLines(true)}
            className="flex w-full items-center justify-between border-y border-chat-code-border/60 px-3 py-1 font-mono text-2xs tabular-nums text-chat-foreground-faint transition-colors hover:text-chat-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
          >
            <span>
              {t('components.native-chat.toolFlow.omittedLines', '⋯ {{count}} lines omitted', {
                count: elided.omittedLines,
                defaultValue_one: '⋯ {{count}} line omitted'
              })}
            </span>
            <span>{t('components.native-chat.toolFlow.expandAll', 'Expand all')}</span>
          </button>
          <CodeSegment
            lines={elided.tail}
            lineNumbers={prepared.lineNumbers?.slice(elided.tailStartIndex)}
            language={prepared.language}
            isError={isError}
            scrollable={false}
          />
        </>
      ) : (
        <>
          <CodeSegment
            lines={prepared.lines}
            lineNumbers={prepared.lineNumbers}
            language={prepared.language}
            isError={isError}
            scrollable={elided.elided}
          />
          {elided.elided ? (
            <button
              type="button"
              data-native-chat-tool-elide-toggle
              onClick={() => setShowAllLines(false)}
              className="flex w-full items-center justify-between border-t border-chat-code-border/60 px-3 py-1 font-mono text-2xs tabular-nums text-chat-foreground-faint transition-colors hover:text-chat-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
            >
              <span>
                {t('components.native-chat.toolFlow.totalLines', '{{count}} lines', {
                  count: elided.totalLines,
                  defaultValue_one: '{{count}} line'
                })}
              </span>
              <span>{t('components.native-chat.toolFlow.collapseMiddle', 'Collapse middle')}</span>
            </button>
          ) : null}
        </>
      )}
      {partial ? (
        <div className="border-t border-chat-code-border/60 px-3 py-1 font-mono text-2xs text-chat-foreground-faint">
          {t(
            'components.native-chat.tool.fullOutputPartial',
            NATIVE_CHAT_TOOL_OUTPUT_COPY.partial,
            partial
          )}
        </div>
      ) : null}
      {clipped ? (
        <div className="flex items-center justify-between gap-2 border-t border-chat-code-border/60 px-3 py-1 font-mono text-2xs text-chat-foreground-faint">
          <button
            type="button"
            disabled={loading}
            onClick={onShowFull}
            className="rounded-sm text-chat-foreground-faint transition-colors hover:text-chat-foreground disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
          >
            {t('components.native-chat.tool.showFullOutput', 'Show full output')}
          </button>
          {failed ? (
            <span className="text-destructive">
              {t('components.native-chat.tool.fullOutputFailed', "Couldn't load the full output.")}
            </span>
          ) : null}
        </div>
      ) : null}
    </div>
  )
}
