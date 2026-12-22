import { useCallback, useEffect, useRef, useState } from 'react'
import type {
  TriggerRequest,
  TriggerSnapshot,
  TriggerSourceView,
  TriggerTemplate
} from '../../../../../shared/automations/trigger-management'
import { useDeferredPending } from '@/components/native-chat/mcp/use-deferred-pending'
import { RAIL_PAGE_GUTTER_X, RailPageScroll } from '@/components/rail-page/RailPage'
import { useIsNarrowerThan } from '@/components/rail-page/use-is-narrower-than'
import { Button } from '@/components/ui/button'
import { useIntlLocale, useTranslate } from '@/i18n/use-translate'
import { installWindowVisibilityInterval } from '@/lib/window-activity/window-visibility-interval'
import { callRuntimeRpc } from '@/runtime/rpc/calls/runtime-rpc-call'
import { formatAutomationRelativeTime } from '../automation-page-parts'
import { REQUEST_TIMEOUT_MS } from '../hosts/automation-capability-probe'
import type { AutomationHostCatalogEntry } from '../hosts/automation-host-catalog-types'
import type { AutomationsPageController } from '../use-automations-page-controller'
import { TriggerHeader } from './TriggerHeader'
import { TriggerInspector } from './TriggerInspector'
import { TriggerSourceRow } from './TriggerSourceRow'
import { TriggerTimeline } from './TriggerTimeline'
import { useTriggerCopy } from './trigger-copy'
import type { TriggerDraft } from './trigger-draft'
import { sourceTitle, templateIdentity } from './trigger-presentation'
import './triggers.css'

type PageProps = {
  hosts: readonly AutomationHostCatalogEntry[]
  now: number
  onAutomations: () => void
  onRuns: () => void
}

type Registry = {
  hostKey?: string
  environmentId?: string
  pairingRevision?: number
}

export function TriggerManagement({
  controller
}: {
  controller: AutomationsPageController
}): React.JSX.Element {
  const { list, local, navigation } = controller
  const [selected, setSelected] = useState<string | null>(null)
  // Each authority owns one trigger registry. Its SSH execution targets share that registry.
  const registries = list.hostCatalog.entries.filter((host) => host.kind === 'self' && host.owner)
  const host =
    selected === null ? registries[0] : registries.find((entry) => entry.stableKey === selected)
  const authority = host?.owner?.authority
  const remote = authority?.kind === 'runtime' ? authority : null
  return (
    <TriggerWorkspace
      key={`${host?.stableKey}:${remote?.pairingRevision}`}
      hosts={registries}
      now={local.relativeNow}
      onAutomations={navigation.showList}
      onRuns={() => navigation.goToLocation({ page: 'runs' })}
      hostKey={host?.stableKey}
      onSelectHost={setSelected}
      environmentId={remote?.environmentId}
      pairingRevision={remote?.pairingRevision}
    />
  )
}

function useTriggerRegistry({ hostKey, environmentId, pairingRevision }: Registry) {
  const [snapshot, setSnapshot] = useState<TriggerSnapshot | null>(null)
  const [request, setRequest] = useState<TriggerRequest | null>(null)
  const [failure, setFailure] = useState<{ id?: string; message: string; create: boolean } | null>(
    null
  )
  const [result, setResult] = useState<{ id: string; message: string } | null>(null)
  const latest = useRef(0)
  const send = useCallback(
    async (action: TriggerRequest, signal?: AbortSignal, background = false) => {
      const revision = ++latest.current
      if (!background) {
        setRequest(action)
        setFailure(null)
        setResult(null)
      }
      const id = 'id' in action ? action.id : undefined
      let next: TriggerSnapshot | undefined
      try {
        next = await callRuntimeRpc<TriggerSnapshot>(
          environmentId ? { kind: 'environment', environmentId } : { kind: 'local' },
          'automation.triggers',
          action,
          {
            timeoutMs: REQUEST_TIMEOUT_MS,
            expectedEnvironmentPairingRevision: pairingRevision,
            signal,
            background
          }
        )
      } catch (error) {
        if (!signal?.aborted && revision === latest.current) {
          setFailure({
            id,
            message: error instanceof Error ? error.message : String(error),
            create: action.op === 'create'
          })
        }
      }
      if (!background && !signal?.aborted) {
        setRequest(null)
      }
      if (!next || signal?.aborted || revision !== latest.current) {
        return undefined
      }
      setSnapshot(next)
      if (id && next.result) {
        setResult({ id, message: next.result })
      }
      return next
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
    if (request || failure || !snapshot) {
      return
    }
    const queued = snapshot.history.some(
      ({ status }) => status === 'pending' || status === 'sending'
    )
    if (!queued && !snapshot.sources.some((source) => source.enabled)) {
      return
    }
    const controller = new AbortController()
    const run = (): void => void send({ op: 'list' }, controller.signal, true)
    if (queued) {
      const timer = setTimeout(run, 1000)
      return () => {
        clearTimeout(timer)
        controller.abort()
      }
    }
    const stop = installWindowVisibilityInterval({
      intervalMs: 15000,
      slowWhileUnfocused: true,
      run
    })
    return () => {
      stop()
      controller.abort()
    }
  }, [snapshot, request, failure, send])
  return { snapshot, request, send, failure, result }
}

const FILTERS = ['all', 'schedule', 'loop', 'stream'] as const
type ModeFilter = (typeof FILTERS)[number]

function TriggerFilters({
  snapshot,
  now,
  filter,
  onFilter
}: {
  snapshot: TriggerSnapshot
  now: number
  filter: ModeFilter
  onFilter: (filter: ModeFilter) => void
}) {
  const c = useTriggerCopy()
  const t = useTranslate()
  const locale = useIntlLocale()
  const counts = { all: snapshot.sources.length, schedule: 0, loop: 0, stream: 0 }
  let active = 0
  for (const source of snapshot.sources) {
    counts[source.mode]++
    if (source.enabled) {
      active++
    }
  }
  const latest = snapshot.history[0]
  return (
    <div className="flex min-h-14 flex-wrap items-center justify-between gap-x-2 gap-y-1 py-2 tabular-nums">
      <div role="group" aria-label={c.title} className="-ml-2 flex flex-wrap items-center gap-0.5">
        {FILTERS.map((key) => (
          <Button
            key={key}
            variant="muted-field-icon"
            size="toolbar"
            aria-pressed={key === filter}
            data-testid={`trigger-filter-${key}`}
            onClick={() => onFilter(key)}
          >
            {c[key]}
            <span className="text-2xs font-normal text-muted-foreground">{counts[key]}</span>
          </Button>
        ))}
      </div>
      <span className="text-xs text-muted-foreground @max-[29rem]/sources:hidden">
        {c.activeCount.replace('{active}', String(active)).replace('{total}', String(counts.all))}
        {latest && (
          <span className="@max-[41rem]/sources:hidden">
            {' '}
            · {c.lastRun} {formatAutomationRelativeTime(latest.at, now, t, locale)}
          </span>
        )}
      </span>
    </div>
  )
}

function TriggerWorkspace({
  now,
  hosts,
  onSelectHost,
  onAutomations,
  onRuns,
  ...registry
}: PageProps &
  Registry & {
    onSelectHost: (key: string) => void
  }) {
  const t = useTranslate()
  const c = useTriggerCopy()
  const { snapshot, request, send, failure, result } = useTriggerRegistry(registry)
  const pending = request !== null
  const busy = useDeferredPending(pending)
  const workspace = useRef<HTMLDivElement>(null)
  const scroll = useRef<HTMLDivElement>(null)
  const nameRef = useRef<HTMLInputElement>(null)
  const narrow = useIsNarrowerThan(workspace, 840)
  const [open, setOpen] = useState<boolean | null>(null)
  const [filter, setFilter] = useState<ModeFilter>('all')
  const [selectedId, setSelectedId] = useState<string>()
  const [drafts, setDrafts] = useState<Record<string, TriggerDraft>>({})
  const sources = snapshot?.sources ?? []
  const visible = filter === 'all' ? sources : sources.filter((source) => source.mode === filter)
  const selected = visible.find((source) => source.id === selectedId) ?? visible[0]
  const inspectorOpen = !!selected && (open ?? !narrow)
  const templates = new Map(snapshot?.templates?.map((item) => [item.id, item]))
  const switchProps = (source: TriggerSourceView) => ({
    source,
    busy: pending,
    template: templates.get(source.templateId ?? source.id),
    dirty: !!drafts[source.id],
    switching:
      request?.op === 'configure' && request.id === source.id ? request.patch.enabled : undefined,
    onToggle: (id: string, enabled: boolean) =>
      void send({ op: 'configure', id, patch: { enabled } })
  })
  const updateDraft = (id: string, action: React.SetStateAction<TriggerDraft>): void => {
    setDrafts((previous) => {
      const draft = typeof action === 'function' ? action(previous[id] ?? {}) : action
      const next = { ...previous }
      if (Object.keys(draft).length) {
        next[id] = draft
      } else {
        delete next[id]
      }
      return next
    })
  }
  const create = async (template: TriggerTemplate) => {
    const names = new Set(sources.map((source) => sourceTitle(source, c)))
    const base = templateIdentity(template, c).label.slice(0, 118)
    let index =
      sources.filter((source) => (source.templateId ?? source.id) === template.id).length + 1
    while (names.has(`${base} ${index}`)) {
      index++
    }
    const next = await send({
      op: 'create',
      templateId: template.id,
      patch: { name: `${base} ${index}` }
    })
    if (next?.createdId) {
      setSelectedId(next.createdId)
      setFilter('all')
      setOpen(true)
      requestAnimationFrame(() =>
        scroll.current?.querySelector('[data-current="true"]')?.scrollIntoView({ block: 'nearest' })
      )
    }
    return next
  }
  const refresh = (): void => void send({ op: 'list' })
  return (
    <>
      <TriggerHeader
        hosts={hosts}
        hostKey={registry.hostKey}
        onSelectHost={onSelectHost}
        onAutomations={onAutomations}
        onRuns={onRuns}
        refresh={refresh}
        pending={pending}
        busy={busy}
        inspectorOpen={inspectorOpen}
        onToggleInspector={() => setOpen(!inspectorOpen)}
        templates={snapshot?.templates}
        onCreate={create}
        nameRef={nameRef}
        error={failure?.create ? failure.message : undefined}
      />
      <div ref={workspace} className="relative flex min-h-0 min-w-0 flex-1">
        <RailPageScroll
          ref={scroll}
          className="scrollbar-sleek min-h-0 min-w-0 flex-1 overflow-auto"
          aria-busy={pending}
        >
          <div className={`@container/sources pb-8 ${RAIL_PAGE_GUTTER_X}`}>
            {!registry.hostKey && (
              <p className="py-4 text-sm text-muted-foreground">
                {t('auto.components.automations.createDestination.placeholder', 'Select a host')}
              </p>
            )}
            {failure && !failure.create && (!inspectorOpen || failure.id !== selected?.id) && (
              <div role="alert" className="flex items-center gap-2 py-2 text-sm">
                <span className="wrap-anywhere text-destructive">{failure.message}</span>
                <Button variant="outline" size="sm" onClick={refresh}>
                  {t('auto.components.automations.externalScope.retryUncheckedHosts', 'Retry')}
                </Button>
              </div>
            )}
            {snapshot && (
              <>
                <TriggerFilters
                  snapshot={snapshot}
                  now={now}
                  filter={filter}
                  onFilter={(next) => {
                    setFilter(next)
                    if (next !== 'all' && selected?.mode !== next) {
                      setSelectedId(sources.find((source) => source.mode === next)?.id)
                    }
                  }}
                />
                {visible.length === 0 && (
                  <p className="py-6 text-center text-sm text-muted-foreground">{c.noSources}</p>
                )}
                {visible.map((source) => (
                  <TriggerSourceRow
                    key={source.id}
                    {...switchProps(source)}
                    bots={snapshot.bots}
                    selected={selected?.id === source.id}
                    onSelect={() => {
                      setSelectedId(source.id)
                      setOpen(true)
                    }}
                  />
                ))}
                <TriggerTimeline snapshot={snapshot} selected={selected} now={now} />
              </>
            )}
          </div>
        </RailPageScroll>
        {snapshot && selected && inspectorOpen && (
          <TriggerInspector
            key={selected.id}
            {...switchProps(selected)}
            bots={snapshot.bots}
            nameRef={nameRef}
            draft={drafts[selected.id] ?? {}}
            setDraft={(action) => updateDraft(selected.id, action)}
            error={failure?.id === selected.id ? failure.message : undefined}
            result={result?.id === selected.id ? result.message : undefined}
            send={async (action) => {
              const next = await send(action)
              if (next && action.op === 'delete') {
                updateDraft(action.id, {})
                setSelectedId(undefined)
                setFilter('all')
              }
              if (next && action.op === 'test') {
                requestAnimationFrame(() =>
                  scroll.current
                    ?.querySelector('[data-status]')
                    ?.scrollIntoView({ block: 'nearest' })
                )
              }
              return next
            }}
          />
        )}
      </div>
    </>
  )
}
