import { createContext, useContext, useId } from 'react'
import { Collapse } from '../../ui/collapse'
import { CollapsibleTrigger } from '../../ui/collapsible'
import { ChevronRight, LoaderCircle } from 'lucide-react'
import { cn } from '@/lib/class-names'
import { SETTINGS_ICON_ROW_RULE_CLASS } from '../../settings/form-controls/SettingsNavigationRow'
import { useIntegrationCardShellClass } from './integration-card-presentation'

export type IntegrationCardStatusTone = 'connected' | 'attention' | 'neutral'

const STATUS_TONE_CLASSES: Record<IntegrationCardStatusTone, string> = {
  connected: 'border-status-success-border bg-status-success-background text-status-success',
  attention: 'border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300',
  neutral: 'border-border bg-background text-muted-foreground'
}

export const IntegrationRow = createContext<{
  open: boolean
  /** Shown beside the card's own actions once the row is open. */
  extraAction?: React.ReactNode
} | null>(null)

export function IntegrationCardShell(props: {
  icon: React.ReactNode
  name: string
  description: React.ReactNode
  statusLabel: string
  statusTone: IntegrationCardStatusTone
  checking?: boolean
  className?: string
  settingsSectionId?: string
  actions?: React.ReactNode
  children?: React.ReactNode
}): React.JSX.Element {
  const row = useContext(IntegrationRow)
  const panelId = useId()
  const shellClass = useIntegrationCardShellClass(props.className)
  const status = props.checking ? (
    <LoaderCircle className="size-4 shrink-0 animate-spin text-muted-foreground" />
  ) : row ? (
    <span className="flex max-w-[50%] shrink-0 items-center gap-1.5 text-settings-detail font-normal text-muted-foreground wrap-anywhere">
      {props.statusTone === 'connected' ? (
        <span aria-hidden className="size-1.5 shrink-0 rounded-full bg-status-success" />
      ) : null}
      {props.statusLabel}
    </span>
  ) : (
    <span
      className={cn(
        'shrink-0 rounded-full border px-2.5 py-1 text-[11px] font-medium',
        STATUS_TONE_CLASSES[props.statusTone]
      )}
    >
      {props.statusLabel}
    </span>
  )

  if (row) {
    return (
      <div className={SETTINGS_ICON_ROW_RULE_CLASS} data-settings-section={props.settingsSectionId}>
        <div className="-mx-5 flex items-center">
          <CollapsibleTrigger
            variant="full-bleed-row"
            aria-controls={panelId}
            className="min-h-[42px] min-w-0 flex-1"
          >
            <span className="flex min-w-0 flex-1 items-center gap-3 px-5">
              <span className="flex size-5 shrink-0 items-center justify-center text-muted-foreground">
                {props.icon}
              </span>
              <span className="min-w-0 flex-1 text-sm font-normal wrap-anywhere">{props.name}</span>
              {status}
              <ChevronRight className="size-4 shrink-0 text-muted-foreground motion-safe:transition-transform motion-safe:duration-200 group-data-[state=open]:rotate-90" />
            </span>
          </CollapsibleTrigger>
        </div>
        <Collapse id={panelId} open={row.open} keepMounted>
          <div className="pb-4 pt-1 @min-[440px]:pl-8">
            <div className="flex flex-wrap items-center gap-2">
              <p className="min-w-0 flex-1 basis-60 text-settings-detail text-muted-foreground [overflow-wrap:anywhere]">
                {props.description}
              </p>
              {props.actions || row.extraAction ? (
                <div className="flex flex-wrap items-center gap-1.5">
                  {row.extraAction}
                  {props.actions}
                </div>
              ) : null}
            </div>
            {props.children}
          </div>
        </Collapse>
      </div>
    )
  }

  return (
    <div className={shellClass} data-settings-section={props.settingsSectionId}>
      <div className="flex flex-wrap items-start gap-3">
        <span className="shrink-0 text-muted-foreground">{props.icon}</span>
        <div className="min-w-0 flex-1 basis-[16rem] space-y-0.5">
          <p className="text-sm font-medium">{props.name}</p>
          <p className="text-xs text-muted-foreground">{props.description}</p>
        </div>
        {/* Wrap actions before narrow Settings layouts squeeze provider copy into unreadable columns. */}
        <div className="flex basis-full shrink-0 flex-wrap items-center justify-start gap-1.5 min-[1100px]:ml-auto min-[1100px]:basis-auto min-[1100px]:justify-end">
          {props.actions}
          {status}
        </div>
      </div>
      {props.children}
    </div>
  )
}

export function IntegrationCardDetails(props: {
  className?: string
  children: React.ReactNode
}): React.JSX.Element {
  const inRow = useContext(IntegrationRow) !== null
  return (
    <div
      className={cn(
        inRow ? 'mt-1 space-y-1' : 'mt-4 space-y-2 border-t border-border/60 pt-4',
        props.className
      )}
    >
      {props.children}
    </div>
  )
}
