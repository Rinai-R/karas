import { useRef } from 'react'
import { cn } from '@/lib/class-names'
import './native-chat-motion.css'

/**
 * Plays a one-shot entrance animation when a row first mounts in a live turn.
 * `rise` animates a newly sent user bubble up from the composer's bottom-right origin.
 */
export function NativeChatStreamFadeIn({
  enabled = true,
  rise = false,
  className,
  children
}: {
  enabled?: boolean
  rise?: boolean
  className?: string
  children: React.ReactNode
}): React.JSX.Element {
  // Latch initial enabled state so re-renders never replay the entrance animation.
  const playOnMountRef = useRef(enabled)

  return (
    <div
      data-nc-motion={playOnMountRef.current ? (rise ? 'bubble-rise' : 'fade-in') : undefined}
      className={className}
    >
      {children}
    </div>
  )
}

/** Thin, calm rotating arc for live tool runs — replaces heavy spinners. */
export function NativeChatQuietArc({ className }: { className?: string }): React.JSX.Element {
  return (
    <svg
      aria-hidden
      viewBox="0 0 16 16"
      fill="none"
      data-nc-quiet-arc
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
export function NativeChatDrawnCheck({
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
        data-nc-drawn-check={animate ? 'animate' : 'static'}
      />
    </svg>
  )
}

/** Compact vertical rolling counter for live step/tool counts. */
export function NativeChatRollingCount({
  value,
  className
}: {
  value: number
  className?: string
}): React.JSX.Element {
  return (
    <span className={cn('inline-flex overflow-hidden align-baseline tabular-nums', className)}>
      <span key={value} data-nc-rolling-count>
        {value}
      </span>
    </span>
  )
}
