import { cn } from '@/lib/class-names'
import type React from 'react'
import { ChevronRight } from 'lucide-react'

/** Draws a row's top rule from its text, past a 20px icon and its gap, instead of the full width. */
export const SETTINGS_ICON_ROW_RULE_CLASS =
  'relative border-t border-t-transparent! before:pointer-events-none before:absolute before:-top-px before:start-8 before:end-0 before:h-px before:bg-border'

export function SettingsNavigationRow({
  icon,
  title,
  description,
  path,
  wrapPath,
  value,
  onClick
}: {
  icon?: React.ReactNode
  title: string
  description?: string
  path?: string
  wrapPath?: boolean
  value?: string
  onClick: () => void
}): React.JSX.Element {
  return (
    <button
      type="button"
      data-settings-row=""
      data-settings-row-hover=""
      data-settings-description={description || path ? '' : undefined}
      onClick={onClick}
      // The ::after bleeds over the card's px-5 inset as the hit area, fill and focus ring, so the
      // edges stay clickable, the focus ring stays visible, and the divider stays inset.
      className={cn(
        '@container/nav-row relative isolate flex w-full items-center gap-3 py-3 text-left outline-none after:absolute after:-inset-x-5 after:-top-px after:bottom-0 after:-z-10 hover:after:bg-foreground/5 focus-visible:after:rounded-md focus-visible:after:ring-2 focus-visible:after:ring-inset focus-visible:after:ring-ring',
        icon && SETTINGS_ICON_ROW_RULE_CLASS
      )}
    >
      {icon ? (
        <span className="flex size-5 shrink-0 items-center justify-center text-muted-foreground">
          {icon}
        </span>
      ) : null}
      <span className="flex min-w-0 flex-1 flex-col gap-1 @xs/nav-row:flex-row @xs/nav-row:items-center @xs/nav-row:gap-3.5">
        <span className="min-w-0 flex-1">
          <span className="block wrap-anywhere text-sm text-foreground">{title}</span>
          {path ? (
            <span
              className={cn(
                'mt-0.5 block font-mono text-xs text-muted-foreground',
                wrapPath ? 'wrap-anywhere' : 'truncate'
              )}
              title={path}
            >
              {path}
            </span>
          ) : null}
          {description ? (
            <span className="mt-0.5 block wrap-anywhere text-settings-detail text-muted-foreground">
              {description}
            </span>
          ) : null}
        </span>
        {value ? (
          <span
            className="wrap-anywhere text-settings-detail text-muted-foreground @xs/nav-row:max-w-[45%] @xs/nav-row:truncate"
            title={value}
          >
            {value}
          </span>
        ) : null}
      </span>
      <ChevronRight className="size-4 shrink-0 text-muted-foreground" />
    </button>
  )
}
