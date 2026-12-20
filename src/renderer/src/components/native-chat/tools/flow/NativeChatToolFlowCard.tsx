import { useState } from 'react'
import { ChevronRight } from 'lucide-react'
import { NativeChatSettleCheck, NativeChatRunningArc } from '../../motion/NativeChatStreamMotion'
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
  type NativeChatCommandStep,
  type NativeChatWebSearchResult
} from '../../../../../../shared/native-chat/tools/native-chat-tool-identity'
import { NativeChatCopyButton } from '../../messages/actions/NativeChatCopyButton'
import { NativeChatExpandable } from '../../messages/disclosure/NativeChatExpandable'
import {
  NATIVE_CHAT_FLOW_ROW_BUTTON_CLASS,
  NATIVE_CHAT_FLOW_ROW_ICON_SLOT_CLASS,
  NATIVE_CHAT_FLOW_ROW_SURFACE_CLASS
} from '../../messages/events/native-chat-timeline-row'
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
import {
  nativeChatCommandDescription,
  splitChainedShellCommand,
  structuredToolInputPreview
} from './native-chat-tool-flow-command-groups'
import { NativeChatCommandSteps } from './NativeChatCommandSteps'
import { useNativeChatRunningChrome } from './use-native-chat-running-chrome'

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

function FlowCardBody({
  block,
  body,
  label,
  results,
  commandSteps,
  commandLines,
  multilineCommand,
  inputPreview,
  showLineNumbers,
  readStartLine
}: {
  block: NativeChatBlock
  body: NativeChatToolResultBlock | undefined
  label: FlowLabel | null
  results: NativeChatWebSearchResult[]
  commandSteps: readonly NativeChatCommandStep[] | null
  commandLines: readonly string[] | null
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
  const commandLanguage = label?.commandLanguage ?? 'shellscript'
  const hasCommandSteps = commandSteps !== null && commandSteps.length > 0

  return (
    <div className="divide-y divide-chat-code-border/50">
      {results.length > 0 ? <NativeChatSearchResults results={results} embedded /> : null}
      {diff ? <NativeChatDiffView lines={diff} embedded /> : null}
      {!diff && (hasCommandSteps || (commandLines && commandLines.length > 0)) ? (
        <NativeChatCommandSteps
          steps={
            hasCommandSteps
              ? commandSteps
              : (commandLines ?? []).map((command) => ({ command, state: 'completed' as const }))
          }
          settled={isToolCallBlock(block) && block.state !== 'running'}
          failed={isToolCallBlock(block) && block.state === 'failed'}
          language={commandLanguage}
        />
      ) : null}
      {!diff && !hasCommandSteps && !commandLines && multilineCommand ? (
        <pre
          data-native-chat-code-content
          className="overflow-x-auto px-3 py-2 font-mono text-chat-code leading-relaxed whitespace-pre text-chat-foreground scrollbar-sleek"
        >
          <NativeChatHighlightedCode code={multilineCommand} language={commandLanguage} />
        </pre>
      ) : null}
      {!diff && !commandLines && !multilineCommand && inputPreview ? (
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
  const commandSegments =
    isCommand && !hasMultilineCommand ? splitChainedShellCommand(trimmedCommand) : []
  const hasGroupedCommand = commandSegments.length > 1
  const workdir = isCall && isCommand ? nativeChatToolWorkdir(block.input) : null
  const commandDescription = isCall && isCommand ? nativeChatCommandDescription(block.input) : null
  const commandSteps =
    isCall && isCommand && block.commandSteps && block.commandSteps.length > 0
      ? block.commandSteps
      : null
  // Commands with structured steps, an intent header, or chained steps live inside the collapsible rail.
  const commandBodyLines: string[] | null =
    commandSteps === null &&
    isCommand &&
    !hasMultilineCommand &&
    (commandDescription !== null || hasGroupedCommand)
      ? hasGroupedCommand
        ? commandSegments.map((segment) => segment.command)
        : [trimmedCommand]
      : null
  const multilineCommand = hasMultilineCommand
    ? trimmedCommand
    : isCommand
      ? null
      : (label?.commandDetail ?? null)
  const readRange = isCall && category === 'read' ? nativeChatToolReadRange(block.input) : null
  const readStartLine = isCall ? nativeChatToolReadStartLine(block.input) : 1
  const showLineNumbers = category === 'read'
  const inputPreview =
    isCall &&
    category === 'mcpToolCall' &&
    !isCommand &&
    results.length === 0 &&
    diffFromToolCall(block.name, block.input) === null
      ? structuredToolInputPreview(block.input)
      : null
  const hasBodyContent =
    results.length > 0 ||
    commandSteps !== null ||
    commandBodyLines !== null ||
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
  // Visuals follow the held running state, so a call that settles within a few frames never flashes.
  const chrome = useNativeChatRunningChrome(isRunning)
  const showsRunning = chrome.running && !failed
  const iconClass = failed
    ? 'text-destructive'
    : showsRunning
      ? 'text-chat-warning'
      : 'text-chat-foreground-faint'

  const [playEntrance] = useState(() => isRunning)

  const railBorderClass = failed
    ? 'border-destructive/60'
    : showsRunning
      ? 'border-chat-warning/50'
      : 'border-chat-code-border'

  return (
    <div
      data-native-chat-tool-flow-card
      data-native-chat-tool-state={failed ? 'failed' : isRunning ? 'running' : 'settled'}
      data-nc-motion={playEntrance ? 'fade-in' : undefined}
      className="group/tool-card min-w-0 bg-transparent"
    >
      <div className={NATIVE_CHAT_FLOW_ROW_SURFACE_CLASS}>
        <button
          type="button"
          onClick={() => hasBodyContent && onToggle()}
          aria-expanded={hasBodyContent ? expanded : undefined}
          className={cn(
            NATIVE_CHAT_FLOW_ROW_BUTTON_CLASS,
            hasBodyContent ? 'cursor-pointer' : 'cursor-default'
          )}
        >
          <span className={NATIVE_CHAT_FLOW_ROW_ICON_SLOT_CLASS}>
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
          </span>
          {isCommand ? (
            commandDescription ? (
              <span
                className="min-w-0 flex-1 truncate text-chat-foreground-strong"
                title={trimmedCommand}
              >
                {label.verb ? <span className="sr-only">{label.verb} </span> : null}
                {commandDescription}
              </span>
            ) : (
              <span className="flex min-w-0 flex-1 items-baseline gap-1.5" title={trimmedCommand}>
                {label.verb ? <span className="sr-only">{label.verb} </span> : null}
                <span
                  aria-hidden="true"
                  className="shrink-0 select-none text-chat-foreground-faint"
                >
                  $
                </span>
                <span
                  className={cn(
                    'min-w-0 text-chat-foreground-strong',
                    hasMultilineCommand || hasGroupedCommand
                      ? 'truncate'
                      : 'whitespace-pre-wrap [overflow-wrap:anywhere]'
                  )}
                >
                  <NativeChatHighlightedCode
                    code={
                      hasMultilineCommand
                        ? `${firstCommandLine} …`
                        : hasGroupedCommand
                          ? `${commandSegments[0]?.command ?? firstCommandLine} …`
                          : firstCommandLine
                    }
                    language={label.commandLanguage ?? 'shellscript'}
                  />
                </span>
              </span>
            )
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
          <span className="ml-auto flex h-[1lh] shrink-0 items-center gap-2 pl-2 font-mono text-2xs tabular-nums text-chat-foreground-faint">
            {workdir ? (
              <span className="hidden max-w-36 truncate sm:inline" title={workdir}>
                {workdir}
              </span>
            ) : null}
            {showsRunning ? (
              <span className="inline-flex items-center gap-1 text-chat-warning">
                <NativeChatRunningArc className="text-chat-warning" />
                <span>{t('components.native-chat.toolFlow.running', 'running')}</span>
              </span>
            ) : chrome.justFinished && !failed ? (
              <NativeChatSettleCheck animate />
            ) : null}
            {exitCode !== undefined ? (
              <span className={cn(exitCode !== 0 && 'text-destructive')}>
                {t('components.native-chat.tool.exitCode', 'exit {{value0}}', {
                  value0: exitCode
                })}
              </span>
            ) : null}
            {duration ? <span>{duration}</span> : null}
            {hasBodyContent ? (
              <ChevronRight
                aria-hidden="true"
                className={cn(
                  'size-3.5 shrink-0 text-chat-foreground-faint transition-transform motion-reduce:transition-none',
                  expanded && 'rotate-90'
                )}
              />
            ) : null}
          </span>
        </button>
        {copyText ? (
          <NativeChatCopyButton
            text={copyText}
            label={copyLabel}
            className="transition-opacity can-hover:opacity-0 group-hover/tool-card:opacity-100 focus-visible:opacity-100"
          />
        ) : null}
      </div>
      {/* Mounted with the row, so a body that arrives later opens with the height animation; a run
          held visible after it ended opens with its settle, not before. */}
      <NativeChatExpandable open={expanded && hasBodyContent && !(showsRunning && !isRunning)}>
        {hasBodyContent ? (
          <div className={cn('mb-1.5 ml-2 mt-1 rounded-r-md border-l pl-2', railBorderClass)}>
            <FlowCardBody
              block={block}
              body={body}
              label={label}
              results={results}
              commandSteps={commandSteps}
              commandLines={commandBodyLines}
              multilineCommand={multilineCommand}
              inputPreview={inputPreview}
              showLineNumbers={showLineNumbers}
              readStartLine={readStartLine}
            />
          </div>
        ) : null}
      </NativeChatExpandable>
    </div>
  )
}
