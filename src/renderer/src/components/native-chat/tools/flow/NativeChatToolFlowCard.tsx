import { ChevronRight } from 'lucide-react'
import { cn } from '@/lib/class-names'
import { useTranslate } from '@/i18n/use-translate'
import {
  isToolCallBlock,
  isToolResultBlock,
  type NativeChatBlock,
  type NativeChatToolResultBlock
} from '../../../../../../shared/native-chat/native-chat-types'
import {
  diffFromText,
  diffFromToolCall
} from '../../../../../../shared/native-chat/tools/native-chat-diff'
import { nativeChatToolCategory } from '../../../../../../shared/native-chat/tools/native-chat-tool-icon'
import {
  formatToolDuration,
  type NativeChatWebSearchResult
} from '../../../../../../shared/native-chat/tools/native-chat-tool-identity'
import { normalizeToolInput } from '../../../../../../shared/native-chat/tools/native-chat-tool-summary'
import { NativeChatCopyButton } from '../../messages/actions/NativeChatCopyButton'
import { NativeChatExpandable } from '../../messages/disclosure/NativeChatExpandable'
import { NativeChatHighlightedCode } from '../../markdown/code/NativeChatHighlightedCode'
import { NativeChatDiffView } from '../diffs/NativeChatDiffView'
import { NativeChatSearchResults, NativeChatToolName } from '../lines/NativeChatToolAnnotations'
import { NativeChatToolFileTarget } from '../lines/NativeChatToolFileTarget'
import { NativeChatToolIcon } from '../lines/NativeChatToolIcon'
import { NativeChatToolOutput } from '../lines/NativeChatToolOutput'
import {
  nativeChatToolReadRange,
  nativeChatToolReadStartLine,
  nativeChatToolWorkdir
} from './native-chat-tool-flow-format'

type FlowLabel = {
  verb: string | null
  target: string
  title: string
  command: boolean
  filePath: string | null
  fullCommand: string | null
  commandDetail: string | null
  commandLanguage: string | null
}

function structuredInputPreview(input: unknown): string | null {
  const normalized = normalizeToolInput(input)
  if (!normalized || typeof normalized !== 'object' || Array.isArray(normalized)) {
    return null
  }
  const entries = Object.entries(normalized).filter(
    ([, value]) => value !== undefined && value !== ''
  )
  if (entries.length === 0) {
    return null
  }
  try {
    const serialized = JSON.stringify(Object.fromEntries(entries), null, 2)
    return serialized.length <= 2400 ? serialized : `${serialized.slice(0, 2400)}\n…`
  } catch {
    return null
  }
}

function FlowCardBody({
  block,
  body,
  label,
  results,
  multilineCommand,
  inputPreview,
  showLineNumbers,
  readStartLine
}: {
  block: NativeChatBlock
  body: NativeChatToolResultBlock | undefined
  label: FlowLabel | null
  results: NativeChatWebSearchResult[]
  multilineCommand: string | null
  inputPreview: string | null
  showLineNumbers: boolean
  readStartLine: number
}): React.JSX.Element {
  const diff = isToolCallBlock(block)
    ? diffFromToolCall(block.name, block.input)
    : isToolResultBlock(block)
      ? diffFromText(block.output)
      : null
  const hasOutput = body !== undefined && body.output.length > 0

  return (
    <div className="divide-y divide-chat-code-border/60">
      {results.length > 0 ? <NativeChatSearchResults results={results} embedded /> : null}
      {diff ? <NativeChatDiffView lines={diff} embedded /> : null}
      {!diff && multilineCommand ? (
        <pre
          data-native-chat-code-content
          className="overflow-x-auto px-3 py-2 font-mono text-chat-code leading-relaxed whitespace-pre text-chat-foreground scrollbar-sleek"
        >
          <NativeChatHighlightedCode
            code={multilineCommand}
            language={label?.commandLanguage ?? 'shellscript'}
          />
        </pre>
      ) : null}
      {!diff && !multilineCommand && inputPreview ? (
        <pre
          data-native-chat-code-content
          className="overflow-x-auto px-3 py-2 font-mono text-chat-code leading-relaxed whitespace-pre text-chat-foreground scrollbar-sleek"
        >
          <NativeChatHighlightedCode code={inputPreview} language="json" />
        </pre>
      ) : null}
      {body && (hasOutput || body.fullOutputItemId !== undefined || body.isError) ? (
        <NativeChatToolOutput
          body={body}
          embedded
          filePath={label?.filePath}
          startLine={readStartLine}
          showLineNumbers={showLineNumbers}
        />
      ) : null}
    </div>
  )
}

export function NativeChatToolFlowCard({
  block,
  name,
  label,
  body,
  resultPreview,
  failed,
  results,
  expanded,
  onToggle
}: {
  block: NativeChatBlock
  name: string
  label: FlowLabel | null
  body: NativeChatToolResultBlock | undefined
  resultPreview: string
  failed: boolean
  results: NativeChatWebSearchResult[]
  expanded: boolean
  onToggle: () => void
}): React.JSX.Element {
  const t = useTranslate()
  const isCall = isToolCallBlock(block)
  const isRunning = isCall && block.state === 'running'
  const category = isCall ? nativeChatToolCategory(block.name, block.mcpIdentity) : 'unknown'
  const fullCommand = label?.fullCommand ?? null
  const isCommand = label?.command === true && fullCommand !== null
  const trimmedCommand = fullCommand?.trim() ?? ''
  const firstCommandLine = trimmedCommand.split('\n')[0] ?? ''
  const hasMultilineCommand = isCommand && trimmedCommand.includes('\n')
  const multilineCommand = hasMultilineCommand
    ? trimmedCommand
    : isCommand
      ? null
      : (label?.commandDetail ?? null)
  const workdir = isCall && isCommand ? nativeChatToolWorkdir(block.input) : null
  const readRange = isCall && category === 'read' ? nativeChatToolReadRange(block.input) : null
  const readStartLine = isCall ? nativeChatToolReadStartLine(block.input) : 1
  const showLineNumbers = category === 'read'
  const inputPreview =
    isCall &&
    category === 'mcpToolCall' &&
    !isCommand &&
    results.length === 0 &&
    diffFromToolCall(block.name, block.input) === null
      ? structuredInputPreview(block.input)
      : null
  const hasBodyContent =
    results.length > 0 ||
    multilineCommand !== null ||
    inputPreview !== null ||
    (isCall && diffFromToolCall(block.name, block.input) !== null) ||
    (isToolResultBlock(block) && diffFromText(block.output) !== null) ||
    (body !== undefined &&
      (body.output.length > 0 || body.fullOutputItemId !== undefined || body.isError === true))

  const duration = isCall
    ? formatToolDuration(block.durationMs, (value0) =>
        t('components.native-chat.tool.milliseconds', '{{value0}}ms', { value0 })
      )
    : null
  const exitCode = isCall && Number.isSafeInteger(block.exitCode) ? block.exitCode : undefined
  const copyText = fullCommand ?? body?.output ?? ''
  const copyLabel = fullCommand
    ? t('components.native-chat.toolFlow.copyCommand', 'Copy command')
    : t('components.native-chat.toolFlow.copyOutput', 'Copy output')
  const iconClass = failed
    ? 'text-destructive'
    : isRunning
      ? 'text-chat-warning'
      : 'text-chat-foreground-faint'

  const railBorderClass = failed
    ? 'border-destructive/60'
    : isRunning
      ? 'border-chat-warning/50'
      : 'border-chat-code-border'

  return (
    <div
      data-native-chat-tool-flow-card
      data-native-chat-tool-state={failed ? 'failed' : isRunning ? 'running' : 'settled'}
      className="group/tool-card min-w-0 bg-transparent"
    >
      <div className="flex min-h-6 items-center gap-1 rounded-md pr-1 hover:bg-accent/20">
        <button
          type="button"
          onClick={() => hasBodyContent && onToggle()}
          aria-expanded={hasBodyContent ? expanded : undefined}
          className={cn(
            'flex min-h-6 min-w-0 flex-1 items-center gap-1.5 rounded-md px-1 py-0.5 text-left font-mono text-chat-code focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring',
            hasBodyContent ? 'cursor-pointer' : 'cursor-default'
          )}
        >
          {isCall ? (
            <NativeChatToolIcon
              mcpIdentity={block.mcpIdentity}
              rowWord={name}
              input={block.input}
              className={iconClass}
            />
          ) : (
            <span aria-hidden className="size-3.5 shrink-0" />
          )}
          {isCommand ? (
            <span className="flex min-w-0 items-baseline gap-1.5">
              {label.verb ? <span className="sr-only">{label.verb} </span> : null}
              <span aria-hidden="true" className="shrink-0 select-none text-chat-foreground-faint">
                $
              </span>
              <span
                className={cn(
                  'min-w-0 text-chat-foreground-strong',
                  hasMultilineCommand ? 'truncate' : 'whitespace-pre-wrap [overflow-wrap:anywhere]'
                )}
                title={trimmedCommand}
              >
                <NativeChatHighlightedCode
                  code={hasMultilineCommand ? `${firstCommandLine} …` : firstCommandLine}
                  language={label.commandLanguage ?? 'shellscript'}
                />
              </span>
            </span>
          ) : (
            <span className="flex min-w-0 items-baseline gap-1.5">
              {label?.verb && label.verb !== name ? <span className="sr-only">{name} </span> : null}
              <span
                className={cn(
                  'text-chat-foreground-faint',
                  label?.verb ? 'shrink-0' : 'min-w-0 truncate'
                )}
              >
                {label?.verb ??
                  (isCall ? (
                    <NativeChatToolName name={name} mcpIdentity={block.mcpIdentity} />
                  ) : (
                    name
                  ))}
              </span>
              {label?.filePath ? (
                <NativeChatToolFileTarget
                  path={label.filePath}
                  label={label.target}
                  className="min-w-0 truncate text-chat-foreground-strong"
                />
              ) : (label?.target ?? resultPreview) ? (
                <span
                  className="min-w-0 truncate text-chat-foreground-strong"
                  title={label?.title ?? resultPreview}
                >
                  {label?.target ?? resultPreview}
                </span>
              ) : null}
              {readRange ? (
                <span className="shrink-0 text-2xs tabular-nums text-chat-foreground-faint">
                  {readRange}
                </span>
              ) : null}
            </span>
          )}
          <span className="flex shrink-0 items-center gap-2 pl-1.5 font-mono text-2xs tabular-nums text-chat-foreground-faint">
            {workdir ? (
              <span className="hidden max-w-36 truncate sm:inline" title={workdir}>
                {workdir}
              </span>
            ) : null}
            {isRunning ? (
              <span className="inline-flex items-center gap-1 text-chat-warning">
                <span
                  aria-hidden="true"
                  className="size-1.5 rounded-full bg-chat-warning animate-pulse motion-reduce:animate-none"
                />
                <span>{t('components.native-chat.toolFlow.running', 'running')}</span>
              </span>
            ) : null}
            {exitCode !== undefined ? (
              <span className={cn(exitCode !== 0 && 'text-destructive')}>
                {t('components.native-chat.tool.exitCode', 'exit {{value0}}', {
                  value0: exitCode
                })}
              </span>
            ) : null}
            {duration ? <span>{duration}</span> : null}
          </span>
          {hasBodyContent ? (
            <ChevronRight
              aria-hidden="true"
              className={cn(
                'ml-auto size-3.5 shrink-0 text-chat-foreground-faint transition-transform motion-reduce:transition-none',
                expanded && 'rotate-90'
              )}
            />
          ) : null}
        </button>
        {copyText ? (
          <NativeChatCopyButton
            text={copyText}
            label={copyLabel}
            className="transition-opacity can-hover:opacity-0 group-hover/tool-card:opacity-100 focus-visible:opacity-100"
          />
        ) : null}
      </div>
      {hasBodyContent ? (
        <NativeChatExpandable open={expanded}>
          <div className={cn('ml-2 mt-1 border-l pl-2', railBorderClass)}>
            <FlowCardBody
              block={block}
              body={body}
              label={label}
              results={results}
              multilineCommand={multilineCommand}
              inputPreview={inputPreview}
              showLineNumbers={showLineNumbers}
              readStartLine={readStartLine}
            />
          </div>
        </NativeChatExpandable>
      ) : null}
    </div>
  )
}
