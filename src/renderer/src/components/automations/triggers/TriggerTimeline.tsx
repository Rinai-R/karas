import { useState } from 'react'
import { ArrowRight, ChevronRight, History } from 'lucide-react'
import type {
  TriggerSnapshot,
  TriggerSourceView
} from '../../../../../shared/automations/trigger-management'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue
} from '@/components/ui/select'
import { useIntlLocale, useTranslate } from '@/i18n/use-translate'
import { formatAutomationDateTime, formatAutomationRelativeTime } from '../automation-page-parts'
import { useTriggerCopy } from './trigger-copy'
import { sourceTitle, statusColor, statusText } from './trigger-presentation'

export function TriggerTimeline({
  snapshot,
  selected,
  now
}: {
  snapshot: TriggerSnapshot
  selected?: TriggerSourceView
  now: number
}) {
  const c = useTriggerCopy()
  const t = useTranslate()
  const locale = useIntlLocale()
  const [scoped, setScoped] = useState(false)
  const scope = scoped && selected
  const history = scope
    ? snapshot.history.filter((event) => event.source === scope.id)
    : snapshot.history
  const sources = new Map(snapshot.sources.map((source) => [source.id, source]))
  return (
    <section data-testid="trigger-history" className="mt-3.5 border-t border-border pt-3">
      <div className="mb-1 flex h-8 items-center justify-between gap-3">
        <h2 className="shrink-0 text-sm font-semibold">{c.historyTitle}</h2>
        <Select
          value={scope ? 'selected' : 'all'}
          onValueChange={(next) => setScoped(next === 'selected')}
        >
          <SelectTrigger
            size="sm"
            density="compact"
            data-testid="trigger-run-scope"
            aria-label={c.scope}
            surface="inline"
            className="-mr-1.5 max-w-3/5 min-w-0"
          >
            <SelectValue>{scope ? sourceTitle(scope, c) : c.scopeAll}</SelectValue>
          </SelectTrigger>
          <SelectContent align="end">
            <SelectItem value="all">{c.scopeAll}</SelectItem>
            <SelectItem value="selected" disabled={!selected}>
              {c.scopeSelected}
              {selected && ` · ${sourceTitle(selected, c)}`}
            </SelectItem>
          </SelectContent>
        </Select>
      </div>
      {history.length === 0 ? (
        <div className="flex flex-col items-center gap-1.5 px-4 py-8 text-center text-xs text-muted-foreground">
          <History className="mb-1 size-6" />
          <p className="text-sm font-medium text-foreground">{c.noRun}</p>
          <p>{c.emptyHint}</p>
        </div>
      ) : (
        <ol>
          {history.map((event) => {
            const source = sources.get(event.source)
            const title = source ? sourceTitle(source, c) : c.unknownSource
            const simulated = /^(feishu:)?test(\/|%2F)/.test(event.convKey)
            const count =
              event.count === 1
                ? c.singleEvent
                : c.eventsCount.replace('{count}', String(event.count))
            const { status } = event
            return (
              <Collapsible key={event.id} asChild>
                <li
                  data-status={status}
                  data-source={event.source}
                  className="karas-trigger-run karas-trigger-row"
                >
                  <CollapsibleTrigger asChild>
                    <button
                      type="button"
                      className="karas-trigger-run-line group w-full cursor-pointer rounded-md text-left text-[13px] font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      <span
                        data-testid="trigger-history-dot"
                        className={`size-1.5 justify-self-center rounded-full bg-current ${statusColor(status)}`}
                      />
                      <span className="truncate" title={title}>
                        {title}
                      </span>
                      <span className="karas-trigger-result flex min-w-0 items-center gap-1.5 text-settings-detail font-normal text-muted-foreground">
                        {status !== 'dry-run' && status !== 'shadow' && (
                          <>
                            <span className="truncate" title={count}>
                              {simulated ? c.simulated : count}
                            </span>
                            <ArrowRight className="size-3.5 shrink-0" />
                          </>
                        )}
                        <span className={`shrink-0 ${statusColor(status)}`}>
                          {status === 'shadow' ? c.shadowStatus : statusText(status, c)}
                        </span>
                      </span>
                      <time
                        dateTime={new Date(event.at).toISOString()}
                        title={formatAutomationDateTime(event.at, t, locale)}
                        className="text-right text-xs font-normal whitespace-nowrap text-muted-foreground tabular-nums"
                      >
                        {formatAutomationRelativeTime(event.at, now, t, locale)}
                      </time>
                      <ChevronRight className="karas-trigger-chevron size-3.5 text-muted-foreground group-data-[state=open]:rotate-90" />
                    </button>
                  </CollapsibleTrigger>
                  <CollapsibleContent animation="height">
                    <dl className="grid grid-cols-[auto_minmax(0,1fr)] items-baseline gap-x-4 gap-y-1.5 pr-4 pb-3 pl-(--trigger-indent) text-xs text-muted-foreground select-text">
                      <dt>{c.historyKey}</dt>
                      <dd className="font-mono wrap-anywhere">{event.convKey}</dd>
                      <dt>{c.events}</dt>
                      <dd>{count}</dd>
                      {event.detail && (
                        <>
                          <dt>{status === 'delivered' ? c.historyItem : c.historyDetail}</dt>
                          <dd className="font-mono wrap-anywhere">{event.detail}</dd>
                        </>
                      )}
                      {source?.cursor && (
                        <>
                          <dt>{c.historyCursor}</dt>
                          <dd className="scrollbar-sleek max-h-24 overflow-auto font-mono wrap-anywhere">
                            {source.cursor}
                          </dd>
                        </>
                      )}
                    </dl>
                  </CollapsibleContent>
                </li>
              </Collapsible>
            )
          })}
        </ol>
      )}
    </section>
  )
}
