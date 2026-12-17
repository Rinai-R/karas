// Unified one-line timeline row primitives: full-row hit area, shared hover fill, 16px left icon
// slot, and a fixed 20px right affordance slot (`>` or `↗`) aligned across folds, standalone rows,
// notices, item status lines, and Needs you rows.
import { ArrowUpRight, ChevronRight } from 'lucide-react'
import { cn } from '@/lib/class-names'

/** Shared row surface: full-width clickable hit box with matching height and hover fill. */
export const NATIVE_CHAT_TIMELINE_ROW_CLASS =
  'group/timeline-row relative -mx-1.5 flex min-h-7 w-[calc(100%+0.75rem)] items-center gap-2 rounded-md px-1.5 font-sans text-sm leading-relaxed text-chat-foreground-faint transition-colors [[data-native-chat-bot-fold-member]_&]:min-h-6.5'

export const NATIVE_CHAT_TIMELINE_ROW_INTERACTIVE_CLASS = 'hover:bg-accent/20'

/** Fixed 16px left icon slot so 10px status dots and 14px icons share one vertical axis. */
export const NATIVE_CHAT_TIMELINE_ICON_SLOT_CLASS =
  'flex size-4 shrink-0 items-center justify-center'

/** Tool and diff flow-card rows: the -ml-1.5/pl-1.5 pair puts their icon in the timeline icon column. */
export const NATIVE_CHAT_FLOW_ROW_SURFACE_CLASS =
  '-ml-1.5 flex min-h-6 items-start gap-1 rounded-md pr-1 hover:bg-accent/20'

/** Top-aligned, so a title that wraps keeps its icon on the first line and every row's text sits at the same height. */
export const NATIVE_CHAT_FLOW_ROW_BUTTON_CLASS =
  'flex min-h-6 min-w-0 flex-1 items-start gap-2 rounded-md py-0.5 pr-1 pl-1.5 text-left font-mono text-chat-code focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring'

/** The 16px icon column of a flow row, one text line tall. */
export const NATIVE_CHAT_FLOW_ROW_ICON_SLOT_CLASS =
  'flex h-[1lh] w-4 shrink-0 items-center justify-center'

/** Fixed 20px right affordance slot pinned to the row edge; always keeps its width so nothing shifts. */
export const NATIVE_CHAT_TIMELINE_RIGHT_SLOT_CLASS =
  'pointer-events-none relative ms-auto flex size-5 shrink-0 items-center justify-center text-chat-foreground-faint group-hover/timeline-row:text-chat-foreground'

/** Hover/focus-only visibility on hover-capable devices; always visible on touch devices. */
export const NATIVE_CHAT_TIMELINE_RIGHT_REVEAL_CLASS =
  'transition-opacity motion-reduce:transition-none can-hover:opacity-0 group-hover/timeline-row:opacity-100 group-focus-visible/timeline-row:opacity-100 group-has-[:focus-visible]/timeline-row:opacity-100'

export function NativeChatTimelineRightSlot({
  kind,
  open = false,
  revealOnHover = true,
  className
}: {
  kind: 'chevron' | 'open'
  open?: boolean
  /** False for open Needs you rows whose ↗ stays always visible. */
  revealOnHover?: boolean
  className?: string
}): React.JSX.Element {
  return (
    <span
      aria-hidden
      data-timeline-right-slot={kind}
      data-reveal-on-hover={revealOnHover ? 'true' : 'false'}
      className={cn(
        NATIVE_CHAT_TIMELINE_RIGHT_SLOT_CLASS,
        revealOnHover && NATIVE_CHAT_TIMELINE_RIGHT_REVEAL_CLASS,
        className
      )}
    >
      {kind === 'chevron' ? (
        <ChevronRight
          className={cn(
            'size-3.5 shrink-0 transition-transform duration-[190ms] ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none dark:opacity-75',
            open && 'rotate-90'
          )}
        />
      ) : (
        <ArrowUpRight className="size-3.5 shrink-0 dark:opacity-80" />
      )}
    </span>
  )
}
