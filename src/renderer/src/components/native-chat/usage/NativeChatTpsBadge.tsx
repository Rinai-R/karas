import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { cn } from '@/lib/class-names'
import { formatContextTokenCount } from '../../../../../shared/native-chat/native-chat-context-usage-summary'
import { formatNativeChatTps, type NativeChatTpsReading } from './native-chat-tps'

export function NativeChatTpsBadge({
  reading
}: {
  reading: NativeChatTpsReading
}): React.JSX.Element {
  const label = formatNativeChatTps(reading)
  const detail = reading.estimated
    ? `~${formatContextTokenCount(reading.outputTokens)} output tokens in ${reading.durationSeconds.toFixed(1)}s (estimated while streaming)`
    : `${formatContextTokenCount(reading.outputTokens)} output tokens in ${reading.durationSeconds.toFixed(1)}s`

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span
          data-native-chat-tps={Math.round(reading.tokensPerSecond * 10) / 10}
          className={cn(
            'inline-flex h-7 shrink-0 items-center gap-1.5 rounded-md px-1.5 font-mono text-2xs tabular-nums select-none',
            reading.live ? 'text-chat-foreground' : 'text-chat-foreground-faint'
          )}
        >
          {reading.live ? (
            <span
              aria-hidden="true"
              className="size-1.5 rounded-full bg-chat-warning animate-pulse motion-reduce:animate-none"
            />
          ) : null}
          <span>{label}</span>
        </span>
      </TooltipTrigger>
      <TooltipContent side="top" sideOffset={4}>
        {detail}
      </TooltipContent>
    </Tooltip>
  )
}
