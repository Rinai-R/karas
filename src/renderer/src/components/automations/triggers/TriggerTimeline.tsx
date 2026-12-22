import { ChevronDown, History } from 'lucide-react'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import type { TriggerSnapshot } from '../../../../../shared/automations/trigger-management'
import { useTriggerCopy } from './trigger-copy'
import { dotColor, sourceTitle, statusText } from './trigger-presentation'

export function TriggerTimeline({
  snapshot,
  timestamp
}: {
  snapshot: TriggerSnapshot
  timestamp: Intl.DateTimeFormat
}) {
  const c = useTriggerCopy()
  return (
    <section data-testid="trigger-history" className="mt-7">
      <h2 className="mb-3 flex items-center gap-2 text-sm font-semibold">
        <History className="size-4 text-muted-foreground" />
        {c.historyTitle}
      </h2>
      {snapshot.history.length === 0 ? (
        <div className="rounded-xl border border-dashed border-border px-5 py-6 text-center text-sm">
          <p className="font-medium">{c.noRun}</p>
          <p className="mt-1 text-xs text-muted-foreground">{c.emptyHint}</p>
        </div>
      ) : (
        <ol className="divide-y divide-border/60 rounded-xl border border-border/70 bg-card/50 px-4">
          {snapshot.history.map((event) => {
            const source = snapshot.sources.find((s) => s.id === event.source)
            const simulated = /^(feishu:)?test(\/|%2F)/.test(event.convKey)
            return (
              <li key={event.id} data-status={event.status} data-source={event.source}>
                <Collapsible>
                  <CollapsibleTrigger className="group w-full">
                    <span className="flex flex-wrap items-center gap-x-3 gap-y-1 py-3 text-left text-xs text-muted-foreground">
                      <span className="flex min-w-24 items-center gap-2 font-medium text-foreground">
                        <span className={`size-2 rounded-full ${dotColor(event.status)}`} />
                        {statusText(event.status, c)}
                      </span>
                      <span className="min-w-32 flex-1">
                        <span className="block text-sm text-foreground">
                          {source ? sourceTitle(source, c) : c.feed}
                        </span>
                        {simulated && c.simulated}
                      </span>
                      <span>
                        {event.count === 1
                          ? c.singleEvent
                          : c.eventsCount.replace('{count}', String(event.count))}
                      </span>
                      <time className="tabular-nums">{timestamp.format(event.at)}</time>
                      <ChevronDown className="size-3.5 motion-safe:transition-transform group-data-[state=open]:rotate-180" />
                    </span>
                  </CollapsibleTrigger>
                  <CollapsibleContent animation="height">
                    <dl className="mb-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 rounded-lg bg-muted/50 p-3 text-xs text-muted-foreground">
                      <dt>{c.historyKey}</dt>
                      <dd className="font-mono wrap-anywhere">{event.convKey}</dd>
                      {event.detail && (
                        <>
                          <dt>{event.status === 'delivered' ? c.historyItem : c.historyDetail}</dt>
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
                </Collapsible>
              </li>
            )
          })}
        </ol>
      )}
    </section>
  )
}
