import { X } from 'lucide-react'
import { cn } from '@/lib/class-names'
import { useTranslate } from '@/i18n/use-translate'
import {
  formatToolDuration,
  type NativeChatCommandStep
} from '../../../../../../shared/native-chat/tools/native-chat-tool-identity'
import { NativeChatHighlightedCode } from '../../markdown/code/NativeChatHighlightedCode'
import { NativeChatQuietArc } from '../../motion/NativeChatStreamMotion'

/**
 * Renders structured per-statement shell execution progress, timing, and error markers
 * (OMP-style live & settled command trace; works for any agent emitting `commandSteps`).
 */
export function NativeChatCommandSteps({
  steps,
  language = 'shellscript'
}: {
  steps: readonly NativeChatCommandStep[]
  language?: string
}): React.JSX.Element {
  const t = useTranslate()

  return (
    <div
      data-native-chat-code-content
      data-native-chat-command-steps
      className="flex flex-col overflow-x-auto px-2 py-1.5 font-mono text-chat-code leading-relaxed scrollbar-sleek"
    >
      {steps.map((step, index) => {
        const isRunning = step.state === 'running'
        const isFailed = step.state === 'failed'
        const isDimmed = step.state === 'pending' || step.state === 'skipped'
        const duration =
          step.durationMs !== undefined
            ? formatToolDuration(step.durationMs, (value0) =>
                t('components.native-chat.tool.milliseconds', '{{value0}}ms', { value0 })
              )
            : null

        return (
          <div
            key={`${index}:${step.command}`}
            data-command-step-state={step.state}
            className={cn(
              'flex min-w-0 items-start gap-1.5 rounded transition-colors',
              (isRunning || isFailed) && '-mx-1.5 px-1.5',
              isRunning && 'bg-chat-warning/[0.08]',
              isFailed && 'bg-destructive/[0.1]',
              isDimmed && 'opacity-45'
            )}
          >
            {isRunning ? (
              <span className="flex h-[1lh] shrink-0 items-center">
                <NativeChatQuietArc className="size-3 text-chat-warning" />
              </span>
            ) : isFailed ? (
              <span className="flex h-[1lh] shrink-0 items-center text-destructive">
                <X aria-hidden className="size-3" />
              </span>
            ) : null}
            <span
              className={cn(
                'min-w-0 flex-1 whitespace-pre-wrap [overflow-wrap:anywhere]',
                isFailed ? 'text-destructive' : 'text-chat-foreground-strong'
              )}
            >
              <NativeChatHighlightedCode code={step.command} language={language} />
            </span>
            {isFailed || duration ? (
              <span className="ml-auto flex h-[1lh] shrink-0 items-center gap-1.5 font-mono text-2xs tabular-nums text-chat-foreground-faint">
                {isFailed && step.exitCode !== undefined ? (
                  <span className="text-destructive">
                    {t('components.native-chat.tool.exitCode', 'exit {{value0}}', {
                      value0: step.exitCode
                    })}
                  </span>
                ) : null}
                {duration ? <span>{duration}</span> : null}
              </span>
            ) : null}
          </div>
        )
      })}
    </div>
  )
}
