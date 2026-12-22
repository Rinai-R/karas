import { useCallback, useEffect, useState } from 'react'
import type {
  TriggerRequest,
  TriggerSnapshot
} from '../../../../../shared/automations/trigger-management'
import { useDeferredPending } from '@/components/native-chat/mcp/use-deferred-pending'
import { RAIL_PAGE_GUTTER_X, RailPageScroll } from '@/components/rail-page/RailPage'
import { RailPageHeader, RailPageRefreshButton } from '@/components/rail-page/RailPageHeader'
import { RailPageToolbar } from '@/components/rail-page/RailPageToolbar'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { TriggerTimeline } from './TriggerTimeline'
import { useTriggerCopy } from './trigger-copy'
import { Button } from '@/components/ui/button'
import { HostCombobox } from '@/components/host-picker/HostCombobox'
import { uiDateTimeFormat } from '@/i18n/ui-intl-formatters'
import { useIntlLocale, useTranslate } from '@/i18n/use-translate'
import { cn } from '@/lib/class-names'
import { installWindowVisibilityInterval } from '@/lib/window-activity/window-visibility-interval'
import { callRuntimeRpc } from '@/runtime/rpc/calls/runtime-rpc-call'
import { REQUEST_TIMEOUT_MS } from '../hosts/automation-capability-probe'
import type { AutomationHostCatalogEntry } from '../hosts/automation-host-catalog-types'
import {
  AUTOMATIONS_FLUSH_BAND_CLASS,
  AUTOMATIONS_FLUSH_TABS_CLASS
} from '../use-automations-list-chrome'
import { TriggerSourceRow } from './TriggerSourceRow'

const TIMESTAMP: Intl.DateTimeFormatOptions = {
  month: 'short',
  day: 'numeric',
  hour: '2-digit',
  minute: '2-digit'
}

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
  const c = useTriggerCopy()
  const [filter, setFilter] = useState('all')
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
    const controller = new AbortController()
    if (!queued) {
      if (!snapshot.sources.some((source) => source.enabled)) {
        return
      }
      const stop = installWindowVisibilityInterval({
        intervalMs: 15000,
        slowWhileUnfocused: true,
        run: () => void send({ op: 'list' }, controller.signal, true)
      })
      return () => {
        stop()
        controller.abort()
      }
    }
    const timer = setTimeout(() => void send({ op: 'list' }, controller.signal, true), 1000)
    return () => {
      clearTimeout(timer)
      controller.abort()
    }
  }, [snapshot, pending, failure, send])

  const latest = snapshot?.history[0]
  const enabled = snapshot?.sources.filter((s) => s.enabled).length ?? 0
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
          'aria-label': `${title} · ${c.title}`,
          tabIndex: -1
        }}
        className={AUTOMATIONS_FLUSH_BAND_CLASS}
        actions={
          <>
            <HostCombobox
              value={hostKey ?? ''}
              onChange={onSelectHost}
              options={hosts.map((host) => ({ id: host.stableKey, label: host.label }))}
              disabled={pending}
              ariaLabel={hostLabel}
              placeholder={chooseHost}
              size="sm"
              className="w-auto max-w-40"
            />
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
        <div className={cn('mx-auto w-full max-w-[860px] pt-3 pb-12', RAIL_PAGE_GUTTER_X)}>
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
              <div className="mb-5 flex flex-wrap items-end justify-between gap-3">
                <div>
                  <h1 className="text-xl font-semibold tracking-tight">{c.title}</h1>
                  <p className="mt-1 text-sm text-muted-foreground">{c.subtitle}</p>
                </div>
                <div className="flex items-center gap-2 text-xs text-muted-foreground tabular-nums">
                  <span
                    className={`size-1.5 rounded-full ${enabled ? 'bg-status-success' : 'bg-muted-foreground/50'}`}
                  />
                  {c.activeCount
                    .replace('{active}', String(enabled))
                    .replace('{total}', String(snapshot.sources.length))}
                  {latest && (
                    <span className="border-l border-border pl-2">
                      {c.lastRun} · {timestamp.format(latest.at)}
                    </span>
                  )}
                </div>
              </div>
              <div className="mb-3 flex">
                <ToggleGroup
                  variant="segmented-card"
                  className="w-fit grid-cols-4"
                  size="sm"
                  type="single"
                  aria-label={c.title}
                  value={filter}
                  onValueChange={(next) => {
                    if (next) {
                      setFilter(next)
                    }
                  }}
                >
                  {(['all', 'schedule', 'loop', 'stream'] as const).map((key) => (
                    <ToggleGroupItem key={key} value={key} data-testid={`trigger-filter-${key}`}>
                      {c[key]}
                    </ToggleGroupItem>
                  ))}
                </ToggleGroup>
              </div>
              <div className="space-y-2.5">
                {snapshot.sources.map((source) => (
                  <div key={source.id} hidden={filter !== 'all' && filter !== source.mode}>
                    <TriggerSourceRow
                      source={source}
                      bots={snapshot.bots}
                      timestamp={timestamp}
                      busy={pending}
                      error={failure?.id === source.id ? failure.message : undefined}
                      result={result?.id === source.id ? result.message : undefined}
                      send={send}
                    />
                  </div>
                ))}
              </div>
              <TriggerTimeline snapshot={snapshot} timestamp={timestamp} />
            </>
          )}
        </div>
      </RailPageScroll>
    </>
  )
}
