import { cn } from '@/lib/class-names'
import './native-chat-motion.css'

/** Thin, calm rotating arc for live tool runs — replaces heavy spinners. */
export function NativeChatRunningArc({ className }: { className?: string }): React.JSX.Element {
  return (
    <svg
      aria-hidden
      viewBox="0 0 16 16"
      fill="none"
      data-nc-running-arc
      className={cn('size-3.5 shrink-0 text-chat-foreground-faint', className)}
    >
      <circle cx="8" cy="8" r="5.5" stroke="currentColor" strokeOpacity="0.22" strokeWidth="1.5" />
      <circle
        cx="8"
        cy="8"
        r="5.5"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeDasharray="11 24"
      />
    </svg>
  )
}

/** Single-stroke SVG checkmark that draws itself once when a live tool run settles. */
export function NativeChatSettleCheck({
  animate = false,
  className
}: {
  animate?: boolean
  className?: string
}): React.JSX.Element {
  return (
    <svg
      aria-hidden
      viewBox="0 0 14 14"
      fill="none"
      className={cn('size-3 shrink-0 text-chat-foreground-faint', className)}
    >
      <path
        d="M2.75 7.35 5.6 10.2 11.25 4.2"
        stroke="currentColor"
        strokeWidth="1.55"
        strokeLinecap="round"
        strokeLinejoin="round"
        data-nc-settle-check={animate ? 'animate' : 'static'}
      />
    </svg>
  )
}

/** Compact vertical rolling counter for live step/tool counts. */
export function NativeChatCountChange({
  value,
  className
}: {
  value: number
  className?: string
}): React.JSX.Element {
  return (
    <span className={cn('inline-flex overflow-hidden align-baseline tabular-nums', className)}>
      <span key={value} data-nc-count-change>
        {value}
      </span>
    </span>
  )
}
