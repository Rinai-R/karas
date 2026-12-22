import { Bot } from 'lucide-react'
import type {
  TriggerSnapshot,
  TriggerSourceView,
  TriggerTemplate
} from '../../../../../shared/automations/trigger-management'
import { Switch } from '@/components/ui/switch'
import { useIntlLocale } from '@/i18n/use-translate'
import { useTriggerCopy } from './trigger-copy'
import { hasObsoleteFields, pluginFieldIssue } from './trigger-draft'
import {
  sourceSummary,
  sourceTitle,
  statusColor,
  statusText,
  templateIdentity
} from './trigger-presentation'

export type TriggerSwitchProps = {
  source: TriggerSourceView
  template?: TriggerTemplate
  dirty: boolean
  busy: boolean
  switching?: boolean
  onToggle: (id: string, enabled: boolean) => void
}

export function TriggerSwitch({
  source,
  template,
  dirty,
  busy,
  switching,
  onToggle
}: TriggerSwitchProps) {
  const c = useTriggerCopy()
  const github = (source.templateId ?? source.id) === 'builtin:github-stream'
  const incomplete =
    !source.enabled &&
    (dirty ||
      hasObsoleteFields(source, template) ||
      (github && !source.config.repository) ||
      template?.configFields?.some((field) =>
        pluginFieldIssue(field, source.config.pluginConfig?.[field.key] ?? field.defaultValue)
      ))
  const unavailable = source.health === 'plugin unavailable'
  return (
    <Switch
      variant="accent"
      data-testid="trigger-enabled"
      data-blocked={unavailable || incomplete || undefined}
      aria-label={`${sourceTitle(source, c)} · ${c.running}`}
      aria-busy={switching !== undefined}
      title={unavailable ? c.unavailable : incomplete ? c.saveFirst : undefined}
      checked={switching ?? source.enabled}
      disabled={busy || incomplete || unavailable}
      onCheckedChange={(enabled) => onToggle(source.id, enabled)}
    />
  )
}

export function TriggerSourceRow({
  bots,
  selected,
  onSelect,
  ...props
}: TriggerSwitchProps & {
  bots: TriggerSnapshot['bots']
  selected: boolean
  onSelect: () => void
}): React.JSX.Element {
  const { source, template, dirty } = props
  const { id, mode, config, shadow, health } = source
  const c = useTriggerCopy()
  const locale = useIntlLocale()
  const bot = bots.find((entry) => entry.id === config.botId)
  const { Icon, label } = templateIdentity(template ?? source, c)
  const title = sourceTitle(source, c)
  const summary = sourceSummary(source, c, locale, template)
  const state = statusText(health, c)
  return (
    <article
      data-testid={`trigger-${id}`}
      data-mode={mode}
      data-current={selected}
      data-template={source.templateId ?? source.id}
      className="karas-trigger-source karas-trigger-row flex items-center gap-4 @max-[32rem]/sources:gap-2"
    >
      <button
        type="button"
        aria-pressed={selected}
        data-testid="trigger-details"
        onClick={onSelect}
        className="karas-trigger-source-target min-w-0 flex-1 cursor-pointer rounded-md py-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <Icon className={`size-4 ${selected ? 'text-theme-accent' : 'text-muted-foreground'}`} />
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="flex items-center gap-1.5">
            <span className="truncate text-sm font-semibold" title={title}>
              {title}
            </span>
            <span
              className="max-w-1/2 shrink-0 truncate rounded-sm bg-foreground/5 px-1.5 text-2xs text-muted-foreground"
              title={label}
            >
              {label}
              {shadow && ` · ${c.isolated}`}
            </span>
            {dirty && (
              <span
                className="size-1.5 shrink-0 rounded-full bg-status-warning"
                title={c.pendingChanges}
              />
            )}
          </span>
          <span
            title={summary}
            className="truncate text-settings-detail text-muted-foreground @max-[35rem]/sources:line-clamp-2 @max-[35rem]/sources:wrap-anywhere @max-[35rem]/sources:whitespace-normal"
          >
            {summary}
          </span>
        </span>
        <span className="min-w-0 text-xs text-muted-foreground @max-[24rem]/sources:hidden">
          {bot ? (
            <span className="inline-flex max-w-full items-center gap-1.5 rounded-full bg-foreground/5 px-2 py-1 align-middle">
              <Bot className="size-3.5 shrink-0" />
              <span className="truncate">{bot.name}</span>
            </span>
          ) : shadow ? (
            '—'
          ) : (
            c.noBot
          )}
        </span>
        <span
          className="flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground"
          title={state}
        >
          <span className={`size-1.5 shrink-0 rounded-full bg-current ${statusColor(health)}`} />
          <span className="truncate @max-[32rem]/sources:sr-only">{state}</span>
        </span>
      </button>
      <TriggerSwitch {...props} />
    </article>
  )
}
