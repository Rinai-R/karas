import { useCallback, useEffect, useState } from 'react'
import type {
  TriggerRequest,
  TriggerSnapshot
} from '../../../../../shared/automations/trigger-management'
import { useDeferredPending } from '@/components/native-chat/mcp/use-deferred-pending'
import { RAIL_PAGE_GUTTER_X, RailPageScroll } from '@/components/rail-page/RailPage'
import { RailPageHeader, RailPageRefreshButton } from '@/components/rail-page/RailPageHeader'
import { RailPageToolbar } from '@/components/rail-page/RailPageToolbar'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue
} from '@/components/ui/select'
import { uiDateTimeFormat } from '@/i18n/ui-intl-formatters'
import { useIntlLocale, useTranslate } from '@/i18n/use-translate'
import { cn } from '@/lib/class-names'
import { callRuntimeRpc } from '@/runtime/rpc/calls/runtime-rpc-call'
import { REQUEST_TIMEOUT_MS } from '../hosts/automation-capability-probe'
import type { AutomationHostCatalogEntry } from '../hosts/automation-host-catalog-types'
import {
  AUTOMATIONS_FLUSH_BAND_CLASS,
  AUTOMATIONS_FLUSH_TABS_CLASS,
  TRIGGERS_LABEL
} from '../use-automations-list-chrome'
import { TriggerSourceRow } from './TriggerSourceRow'

const TIMESTAMP: Intl.DateTimeFormatOptions = { dateStyle: 'medium', timeStyle: 'medium' }

type PageProps = {
  title: string
  tabs: React.ReactNode
  hosts: readonly AutomationHostCatalogEntry[]
}

export function TriggerManagement({ title, tabs, hosts }: PageProps): React.JSX.Element {
  const [selected, setSelected] = useState<string | null>(null)
  // Each authority owns one trigger registry. Its SSH execution targets share that registry.
  const registries = hosts.filter((host) => host.kind === 'self' && host.owner)
  const host =
    selected === null ? registries[0] : registries.find((entry) => entry.stableKey === selected)
  const authority = host?.owner?.authority
  const remote = authority?.kind === 'runtime' ? authority : null
  return (
    <TriggerRegistry
      key={`${host?.stableKey}:${remote?.pairingRevision}`}
      title={title}
      tabs={tabs}
      hosts={registries}
      hostKey={host?.stableKey}
      onSelectHost={setSelected}
      environmentId={remote?.environmentId}
      pairingRevision={remote?.pairingRevision}
    />
  )
}

function TriggerRegistry({
  title,
  tabs,
  hosts,
  hostKey,
  onSelectHost,
  environmentId,
  pairingRevision
}: PageProps & {
  hostKey: string | undefined
  onSelectHost: (key: string) => void
  environmentId: string | undefined
  pairingRevision: number | undefined
}): React.JSX.Element {
  const t = useTranslate()
  const timestamp = uiDateTimeFormat(TIMESTAMP, useIntlLocale())
  const [snapshot, setSnapshot] = useState<TriggerSnapshot | null>(null)
  const [pending, setPending] = useState(false)
  const showBusy = useDeferredPending(pending)
  const [failure, setFailure] = useState<{ id?: string; message: string } | null>(null)
  const [result, setResult] = useState<{ id: string; message: string } | null>(null)

  const send = useCallback(
    async (request: TriggerRequest, signal?: AbortSignal, background = false) => {
      if (!background) {
        setPending(true)
        setFailure(null)
        setResult(null)
      }
      const id = request.op === 'list' ? undefined : request.id
      try {
        const next = await callRuntimeRpc<TriggerSnapshot>(
          environmentId ? { kind: 'environment', environmentId } : { kind: 'local' },
          'automation.triggers',
          request,
          {
            timeoutMs: REQUEST_TIMEOUT_MS,
            expectedEnvironmentPairingRevision: pairingRevision,
            signal,
            background
          }
        )
        if (signal?.aborted) {
          return false
        }
        setSnapshot(next)
        if (id && next.result) {
          setResult({ id, message: next.result })
        }
        if (!background) {
          setPending(false)
        }
        return true
      } catch (error) {
        if (signal?.aborted) {
          return false
        }
        setFailure({ id, message: error instanceof Error ? error.message : String(error) })
        if (!background) {
          setPending(false)
        }
        return false
      }
    },
    [environmentId, pairingRevision]
  )

  useEffect(() => {
    if (!hostKey) {
      return
    }
    const controller = new AbortController()
    void send({ op: 'list' }, controller.signal)
    return () => controller.abort()
  }, [hostKey, send])

  // A test returns as soon as it enters the queue. Refresh until the host records delivery.
  useEffect(() => {
    if (pending || failure || !snapshot) {
      return
    }
    const queued = snapshot.history.find(
      ({ status }) => status === 'pending' || status === 'sending'
    )
    if (!queued) {
      return
    }
    const controller = new AbortController()
    const timer = setTimeout(() => void send({ op: 'list' }, controller.signal, true), 1000)
    return () => {
      clearTimeout(timer)
      controller.abort()
    }
  }, [snapshot, pending, failure, send])

  const refresh = (): void => {
    void send({ op: 'list' })
  }
  const hostLabel = t('auto.components.automations.AutomationRunsDashboard.host', 'Host')
  const chooseHost = t('auto.components.automations.createDestination.placeholder', 'Select a host')
  return (
    <>
      <RailPageHeader
        title={title}
        headingProps={{
          'data-automations-page-title': '',
          'aria-label': `${title} · ${TRIGGERS_LABEL}`,
          tabIndex: -1
        }}
        className={AUTOMATIONS_FLUSH_BAND_CLASS}
        actions={
          <>
            <Select value={hostKey ?? ''} onValueChange={onSelectHost} disabled={pending}>
              <SelectTrigger
                data-testid="trigger-host"
                aria-label={hostLabel}
                size="sm"
                className="max-w-40"
              >
                <SelectValue placeholder={chooseHost} />
              </SelectTrigger>
              <SelectContent>
                {hosts.map((host) => (
                  <SelectItem key={host.stableKey} value={host.stableKey}>
                    {host.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <RailPageRefreshButton
              label={t('resourceManager.refresh', 'Refresh')}
              busy={showBusy}
              disabled={!hostKey || pending}
              onRefresh={refresh}
            />
          </>
        }
      />
      <RailPageToolbar start={tabs} className={AUTOMATIONS_FLUSH_TABS_CLASS} />
      <RailPageScroll className="scrollbar-sleek min-h-0 flex-1 overflow-auto" aria-busy={pending}>
        <div className={cn('pb-10', RAIL_PAGE_GUTTER_X)}>
          {!hostKey && <p className="text-sm text-muted-foreground">{chooseHost}</p>}
          {failure && !failure.id && (
            <div role="alert" className="flex items-center gap-2 py-2 text-sm">
              <span className="wrap-anywhere text-destructive">{failure.message}</span>
              <Button variant="outline" size="sm" onClick={refresh}>
                {t('auto.components.automations.externalScope.retryUncheckedHosts', 'Retry')}
              </Button>
            </div>
          )}
          {snapshot && (
            <>
              <div className="divide-y divide-border">
                {snapshot.sources.map((source) => (
                  <TriggerSourceRow
                    key={source.id}
                    source={source}
                    bots={snapshot.bots}
                    timestamp={timestamp}
                    busy={pending}
                    error={failure?.id === source.id ? failure.message : undefined}
                    result={result?.id === source.id ? result.message : undefined}
                    send={send}
                  />
                ))}
              </div>
              <section className="mt-6" data-testid="trigger-history">
                <h2 className="mb-2 text-sm font-semibold">
                  {t('browser.history.menuItem', 'History')}
                </h2>
                {snapshot.history.length === 0 && (
                  <p className="text-xs text-muted-foreground">
                    {t('auto.components.automations.AutomationRunsDashboard.noRuns', 'No runs yet')}
                  </p>
                )}
                <ol className="divide-y divide-border">
                  {snapshot.history.map((event) => (
                    <li
                      key={event.id}
                      data-source={event.source}
                      data-status={event.status}
                      className="space-y-1 py-2 text-xs wrap-anywhere"
                    >
                      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                        <time className="text-muted-foreground tabular-nums">
                          {timestamp.format(event.at)}
                        </time>
                        <code>{event.source}</code>
                        <Badge variant="compactOutline">{event.status}</Badge>
                        <span>
                          {t('automations.botEvents.label', 'Events')} · {event.count}
                        </span>
                      </div>
                      <div className="font-mono text-muted-foreground">{event.convKey}</div>
                      {event.detail && <p>{event.detail}</p>}
                    </li>
                  ))}
                </ol>
              </section>
            </>
          )}
        </div>
      </RailPageScroll>
    </>
  )
}
