import type React from 'react'
import { useId, useLayoutEffect, useRef, useState } from 'react'
import { ChevronRight } from 'lucide-react'
import { Collapse } from '@/components/ui/collapse'
import { cn } from '@/lib/class-names'
import { revealInSettingsList } from '../../section-layout/settings-list-scroll'
import { SETTINGS_GROUP_NESTED_INSET_CLASS } from '../../section-layout/SettingsGroup'
import { useSettingsTargetReveal } from '../../section-layout/settings-target-highlight'
import { FONT_CHEVRON_MOTION_CLASS } from './font-collapse-motion'

/** One place's fonts: its current font while closed, its rows and a preview while open. */
export function FontAreaDisclosure({
  title,
  value,
  open,
  forceOpen,
  onOpenChange,
  children
}: {
  title: string
  value: string
  open: boolean
  forceOpen: boolean
  onOpenChange: (open: boolean) => void
  children: React.ReactNode
}): React.JSX.Element {
  const bodyId = useId()
  const [instant, setInstant] = useState(false)
  const revealTargetRef = useRef<HTMLElement | null>(null)
  const expanded = open || forceOpen
  // Why instant: a jump scrolls to its row at once, so the row must already have its final place.
  const revealRef = useSettingsTargetReveal<HTMLDivElement>((event) => {
    if (!open) {
      revealTargetRef.current = event.target instanceof HTMLElement ? event.target : null
      setInstant(true)
      onOpenChange(true)
    }
  })
  useLayoutEffect(() => {
    const target = revealTargetRef.current
    if (open && target) {
      revealTargetRef.current = null
      revealInSettingsList(target)
    }
  }, [open])

  return (
    <div ref={revealRef}>
      <button
        type="button"
        data-settings-row=""
        data-settings-row-hover=""
        aria-expanded={expanded}
        aria-controls={bodyId}
        disabled={forceOpen}
        onClick={() => {
          setInstant(false)
          onOpenChange(!open)
        }}
        // Matches SettingsNavigationRow: the ::after bleeds over the card inset as hit area, fill and ring.
        className="relative isolate flex min-h-11 w-full items-center gap-3 text-left text-sm outline-none after:absolute after:-inset-x-5 after:-top-px after:bottom-0 after:-z-10 enabled:hover:after:bg-foreground/5 focus-visible:after:rounded-md focus-visible:after:ring-2 focus-visible:after:ring-inset focus-visible:after:ring-ring"
      >
        <span className={cn('shrink-0 text-foreground', expanded && 'font-medium')}>{title}</span>
        <span className="min-w-0 flex-1 truncate text-right text-settings-detail text-muted-foreground">
          {expanded ? null : value}
        </span>
        <ChevronRight
          aria-hidden="true"
          className={cn(
            'size-4 shrink-0 text-muted-foreground',
            FONT_CHEVRON_MOTION_CLASS,
            expanded && '-rotate-90'
          )}
        />
      </button>
      {/* Stays mounted while collapsed so a settings jump can find and reveal its rows. */}
      <Collapse
        id={bodyId}
        open={expanded}
        keepMounted
        instant={expanded && (instant || forceOpen)}
      >
        <div
          className={cn(
            SETTINGS_GROUP_NESTED_INSET_CLASS,
            'pb-1 [&>[data-settings-row]:first-child]:border-t-transparent!'
          )}
        >
          {children}
        </div>
      </Collapse>
    </div>
  )
}
