import { useState } from 'react'
import { ChevronRight, Clock3, Radio, Repeat2 } from 'lucide-react'
import type {
  TriggerRequest,
  TriggerSnapshot,
  TriggerSourceView
} from '../../../../../shared/automations/trigger-management'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Switch } from '@/components/ui/switch'
import { useTranslate } from '@/i18n/use-translate'
import { TriggerConfiguration, type TriggerDraft, triggerPatch } from './TriggerConfiguration'

const MODE_ICONS = { schedule: Clock3, loop: Repeat2, stream: Radio }
const CURSOR_LABEL = 'Cursor'
const TEST_ACTIONS = {
  preview: 'Dry run',
  deliver: 'Test event → Bot Item',
  shadow: 'Test event → Shadow'
}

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
  const Icon = MODE_ICONS[mode]
  const modeLabel = {
    schedule: t('auto.components.automations.AutomationEditorDialog.c4b19094c2', 'Schedule'),
    loop: 'Loop',
    stream: 'Stream'
  }[mode]
  const name = github
    ? t('components.native-chat.automationRun.github', 'GitHub')
    : feishu
      ? t('bots.lark.service.feishu', 'Feishu')
      : null
  const title = name ? `${name} · ${modeLabel}` : modeLabel
  const summary = github
    ? (config.repository ?? t('auto.components.TaskPage.repository', 'Repository'))
    : source.description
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
    }
  }
  return (
    <Collapsible data-testid={`trigger-${id}`} data-mode={mode} className="my-2">
      <div className="flex items-center gap-3">
        <CollapsibleTrigger variant="row" data-testid="trigger-details" className="min-w-0 flex-1">
          <span className="flex min-w-0 flex-1 items-start gap-2">
            <ChevronRight className="mt-0.5 size-4 shrink-0 text-muted-foreground group-data-[state=open]:rotate-90" />
            <span className="min-w-0 space-y-1">
              <span className="flex flex-wrap items-center gap-2">
                <Icon className="size-4" />
                {title}
                <Badge
                  variant="compactOutline"
                  className="max-w-full wrap-anywhere whitespace-normal"
                >
                  <span className="sr-only">
                    {t('auto.components.TaskPage.8a07f21e76', 'Health')}
                  </span>
                  <span data-testid="trigger-health">{source.health}</span>
                </Badge>
                {dirty && (
                  <Badge variant="compactMuted">
                    {t(
                      'auto.components.NewWorkspaceComposerCard.unsavedChanges',
                      'Unsaved changes'
                    )}
                  </Badge>
                )}
                {bot && (
                  <span className="truncate text-xs font-normal text-muted-foreground">
                    {bot.name}
                  </span>
                )}
              </span>
              <span className="block text-xs font-normal wrap-anywhere text-muted-foreground">
                {summary}
                {needsRepository && <> · {t('settings.project.secrets.notSet', 'Not set')}</>}
              </span>
              <span className="flex flex-wrap gap-x-4 gap-y-1 text-xs font-normal text-muted-foreground">
                <span>
                  {t('auto.components.automations.AutomationRunsDashboard.triggered', 'Triggered')}{' '}
                  ·{' '}
                  <span data-testid="trigger-lastAt" data-at={source.lastAt}>
                    {source.lastAt === null
                      ? t('auto.components.automations.automationPageParts.never', 'Never')
                      : timestamp.format(source.lastAt)}
                  </span>
                </span>
                <span className="min-w-0 truncate">
                  {CURSOR_LABEL} · <code data-testid="trigger-cursor">{source.cursor ?? '—'}</code>
                </span>
              </span>
            </span>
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
      <CollapsibleContent>
        <div className="px-2 pt-2 pb-3 @min-[40rem]/rail-page:pl-8">
          {source.cursor && (
            <pre
              aria-label={CURSOR_LABEL}
              className="scrollbar-sleek mb-3 max-h-24 overflow-auto text-xs wrap-anywhere whitespace-pre-wrap text-muted-foreground"
            >
              {source.cursor}
            </pre>
          )}
          <form onSubmit={(event) => void save(event)} className="space-y-3">
            <TriggerConfiguration
              source={source}
              bots={bots}
              draft={draft}
              setDraft={setDraft}
              disabled={busy}
            />
            <div className="flex flex-wrap items-center gap-2">
              <Button
                type="button"
                data-testid="trigger-dry-run"
                variant="outline"
                size="sm"
                disabled={!canTest}
                onClick={() => void send({ op: 'test', id, dryRun: true })}
              >
                {TEST_ACTIONS.preview}
              </Button>
              <Button
                type="button"
                data-testid="trigger-test"
                variant="outline"
                size="sm"
                disabled={!canTest || !enabled || (!shadow && !bot)}
                onClick={() => void send({ op: 'test', id, dryRun: false })}
              >
                {shadow ? TEST_ACTIONS.shadow : TEST_ACTIONS.deliver}
              </Button>
              <div className="ml-auto flex items-center gap-2">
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
                  {t('auto.components.automations.AutomationEditorDialog.a9d9dccf77', 'Save')}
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
        <p role="status" className="px-2 text-xs wrap-anywhere" data-testid="trigger-result">
          {result}
        </p>
      )}
    </Collapsible>
  )
}
