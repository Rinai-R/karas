import { useState } from 'react'
import {
  ChevronDown,
  CalendarClock,
  Radio,
  Repeat2,
  GitPullRequest,
  Bot,
  MessagesSquare,
  FlaskConical,
  Play
} from 'lucide-react'
import type {
  TriggerRequest,
  TriggerSnapshot,
  TriggerSourceView
} from '../../../../../shared/automations/trigger-management'
import { useIntlLocale, useTranslate } from '@/i18n/use-translate'
import { useTriggerCopy } from './trigger-copy'
import { sourceSummary, sourceTitle, dotColor, statusText } from './trigger-presentation'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Switch } from '@/components/ui/switch'
import { TriggerConfiguration, type TriggerDraft, triggerPatch } from './TriggerConfiguration'

const MODE_ICONS = { schedule: CalendarClock, loop: Repeat2, stream: Radio }
type TriggerSourceProps = {
  source: TriggerSourceView
  bots: TriggerSnapshot['bots']
  timestamp: Intl.DateTimeFormat
  busy: boolean
  error?: string
  result?: string
  send: (request: TriggerRequest) => Promise<boolean>
}

export function TriggerSourceRow({
  source,
  bots,
  timestamp,
  busy,
  error,
  result,
  send
}: TriggerSourceProps): React.JSX.Element {
  const t = useTranslate()
  const [draft, setDraft] = useState<TriggerDraft>({})
  const dirty = Object.keys(draft).length > 0
  const { id, mode, config, enabled, shadow } = source
  const github = id === 'builtin:github-stream'
  const feishu = id === 'builtin:feishu-stream'
  const bot = bots.find((entry) => entry.id === config.botId)
  const c = useTriggerCopy()
  const locale = useIntlLocale()
  const Icon = github ? GitPullRequest : feishu ? MessagesSquare : MODE_ICONS[mode]
  const title = sourceTitle(source, c)
  const summary = sourceSummary(source, c, locale)
  const modeLabel = shadow ? c.isolated : c[mode]
  const [saved, setSaved] = useState(false)
  const counts = result?.match(/^(\d+) accepted · (\d+) duplicate/)
  const needsRepository = github && !config.repository
  const canEnable = !dirty && !needsRepository
  const canTest = !busy && !dirty
  const save = async (event: React.FormEvent<HTMLFormElement>): Promise<void> => {
    event.preventDefault()
    if (!dirty || busy) {
      return
    }
    if (await send({ op: 'configure', id, patch: triggerPatch(draft, source) })) {
      setDraft({})
      setSaved(true)
    }
  }
  return (
    <Collapsible asChild>
      <article
        data-testid={`trigger-${id}`}
        data-mode={mode}
        className="rounded-xl border border-border/80 bg-card/60 shadow-xs motion-safe:transition-colors hover:border-muted-foreground/40 data-[state=open]:bg-card/85"
      >
        <div className="flex items-center gap-3 px-4 py-1.5">
          <CollapsibleTrigger data-testid="trigger-details" className="group min-w-0 flex-1">
            <span className="flex items-center gap-3 py-3 text-left">
              <span className="grid size-10 shrink-0 place-items-center rounded-xl border border-border/60 bg-muted/70 text-foreground/85 shadow-xs motion-safe:transition-colors group-hover:bg-accent">
                <Icon className="size-5" strokeWidth={1.65} />
              </span>
              <span className="min-w-0 flex-1 space-y-1">
                <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
                  <span className="text-sm font-semibold wrap-anywhere">{title}</span>
                  <span className="text-xs text-muted-foreground">{modeLabel}</span>
                  {bot && (
                    <span className="inline-flex min-w-0 items-center gap-1 rounded-md bg-muted/70 px-1.5 py-0.5 text-xs">
                      <Bot className="size-3.5 shrink-0" />
                      <span className="truncate">{bot.name}</span>
                    </span>
                  )}
                </span>
                <span className="block text-xs leading-relaxed wrap-anywhere text-muted-foreground">
                  {summary}
                </span>
              </span>
              <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                <span className={`size-1.5 shrink-0 rounded-full ${dotColor(source.health)}`} />
                {statusText(source.health, c)}
              </span>
              <ChevronDown className="size-4 shrink-0 text-muted-foreground motion-safe:transition-transform motion-safe:duration-150 group-data-[state=open]:rotate-180" />
            </span>
          </CollapsibleTrigger>
          <Switch
            data-testid="trigger-enabled"
            aria-label={`${title} · ${summary} · ${t('auto.components.automations.AutomationDetail.eaa02014f8', 'Enabled')}`}
            checked={enabled}
            disabled={busy || (!enabled && !canEnable)}
            onCheckedChange={(checked) =>
              void send({ op: 'configure', id, patch: { enabled: checked } })
            }
          />
        </div>
        <CollapsibleContent animation="height">
          <div className="mx-4 border-t border-border/60 py-4">
            {source.lastAt !== null && (
              <p className="mb-3 text-xs text-muted-foreground">
                {c.lastRun} · {timestamp.format(source.lastAt)}
              </p>
            )}
            {source.health && statusText(source.health, c) === c.needsAttention && (
              <p role="alert" className="mb-3 text-sm text-destructive">
                {source.health}
              </p>
            )}
            {source.cursor && (
              <details className="mb-3 text-xs text-muted-foreground">
                <summary className="cursor-pointer">{c.historyCursor}</summary>
                <pre
                  data-testid="trigger-cursor"
                  className="scrollbar-sleek mt-2 max-h-24 overflow-auto font-mono wrap-anywhere whitespace-pre-wrap"
                >
                  {source.cursor}
                </pre>
              </details>
            )}
            <form onSubmit={(event) => void save(event)} className="space-y-3">
              <TriggerConfiguration
                source={source}
                bots={bots}
                draft={draft}
                setDraft={(next) => {
                  setSaved(false)
                  setDraft(next)
                }}
                disabled={busy}
              />
              <div className="flex flex-wrap items-center gap-2 border-t border-border/60 pt-4">
                <Button
                  type="button"
                  data-testid="trigger-dry-run"
                  variant="outline"
                  size="sm"
                  disabled={!canTest}
                  onClick={() => void send({ op: 'test', id, dryRun: true })}
                >
                  <FlaskConical />
                  {c.previewAction}
                </Button>
                <Button
                  type="button"
                  data-testid="trigger-test"
                  title={shadow ? c.synthetic : c.creates}
                  variant="outline"
                  size="sm"
                  disabled={!canTest || !enabled || (!shadow && !bot)}
                  onClick={() => void send({ op: 'test', id, dryRun: false })}
                >
                  <Play />
                  {c.simulateAction}
                </Button>
                <div className="ml-auto flex items-center gap-2">
                  <span role="status" className="text-xs text-muted-foreground">
                    {dirty ? c.pendingChanges : null}
                  </span>
                  {dirty && (
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      disabled={busy}
                      onClick={() => setDraft({})}
                    >
                      {t(
                        'auto.components.settings.AutoRenameBranchFromWorkSetting.0de9fda203',
                        'Discard'
                      )}
                    </Button>
                  )}
                  <Button
                    type="submit"
                    size="sm"
                    data-testid="trigger-save"
                    disabled={busy || !dirty}
                  >
                    <span aria-live="polite">
                      {saved && !dirty
                        ? c.savedNotice
                        : t(
                            'auto.components.automations.AutomationEditorDialog.a9d9dccf77',
                            'Save'
                          )}
                    </span>
                  </Button>
                </div>
              </div>
            </form>
          </div>
        </CollapsibleContent>
        {error && (
          <p role="alert" className="px-2 text-sm wrap-anywhere text-destructive">
            {error}
          </p>
        )}
        {result && (
          <p
            role="status"
            className="px-4 pb-3 text-xs wrap-anywhere text-muted-foreground"
            data-testid="trigger-result"
          >
            {counts
              ? c.resultCount.replace('{accepted}', counts[1]).replace('{duplicate}', counts[2])
              : result}
          </p>
        )}
      </article>
    </Collapsible>
  )
}
