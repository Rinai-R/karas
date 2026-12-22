import { CalendarClock, GitPullRequest, MessagesSquare, Radio, Repeat2 } from 'lucide-react'
import type {
  TriggerSourceView,
  TriggerTemplate
} from '../../../../../shared/automations/trigger-management'
import type { TriggerCopy as Copy } from './trigger-copy'
import { triggerInterval } from './trigger-draft'
import { formatTriggerDuration } from './TriggerDurationField'

export function templateIdentity(template: TriggerTemplate | TriggerSourceView, c: Copy) {
  const id = ('templateId' in template && template.templateId) || template.id
  switch (id) {
    case 'builtin:schedule':
      return { Icon: CalendarClock, label: c.schedule, description: c.scheduleHint }
    case 'builtin:loop':
      return { Icon: Repeat2, label: c.loop, description: c.loopHint }
    case 'builtin:github-stream':
      return { Icon: GitPullRequest, label: 'GitHub', description: c.githubHint }
    case 'builtin:feishu-stream':
      return { Icon: MessagesSquare, label: c.feishuName, description: c.synthetic }
    default:
      return {
        Icon:
          template.mode === 'schedule' ? CalendarClock : template.mode === 'loop' ? Repeat2 : Radio,
        label: ('title' in template && template.title) || template.pluginId || template.description,
        description: template.description
      }
  }
}

export function sourceTitle(source: TriggerSourceView, c: Copy): string {
  if (source.config.name) {
    return source.config.name
  }
  switch (source.templateId ?? source.id) {
    case 'builtin:schedule':
      return c.review
    case 'builtin:loop':
      return c.watch
    case 'builtin:github-stream':
      return c.githubName
    case 'builtin:feishu-stream':
      return c.feishuName
    default:
      return source.name ?? source.description
  }
}

export function sourceSummary(
  source: TriggerSourceView,
  c: Copy,
  locale: string,
  template?: TriggerTemplate
): string {
  const { config, mode } = source
  const id = source.templateId ?? source.id
  if (id === 'builtin:feishu-stream') {
    return c.synthetic
  }
  if (id === 'builtin:github-stream') {
    if (!config.repository) {
      return c.repoEmpty
    }
    const events = config.pluginConfig?.events
    const names = Array.isArray(events)
      ? events.map((value) =>
          value === 'issue' || value === 'pull_request' || value === 'check' ? c[value] : value
        )
      : []
    return [config.repository, ...names].join(' · ')
  }
  if (mode === 'schedule' && config.cron) {
    const match = /^(\d+) (\d+) \* \* \*$/.exec(config.cron)
    const time = match
      ? c.summaryDaily.replace(
          '{time}',
          `${match[2].padStart(2, '0')}:${match[1].padStart(2, '0')}`
        )
      : config.cron
    return [time, config.timezone].filter(Boolean).join(' · ')
  }
  const targets: string[] = []
  for (const field of template?.configFields ?? []) {
    const value = config.pluginConfig?.[field.key]
    if (typeof value === 'string' && field.type === 'repo') {
      targets.push(value)
    } else if (typeof value === 'string' && field.type === 'url' && URL.canParse(value)) {
      targets.push(new URL(value).host)
    }
  }
  const ms = triggerInterval(source, template)
  return (
    [
      ...targets,
      id === 'builtin:loop' && config.repository,
      id === 'builtin:loop' && config.prNumber && `#${config.prNumber}`,
      ms && c.summaryInterval.replace('{time}', formatTriggerDuration(ms, locale)),
      config.maxRounds && c.roundLimit.replace('{count}', String(config.maxRounds))
    ]
      .filter(Boolean)
      .join(' · ') ||
    source.description ||
    c.feed
  )
}

export function statusText(status: string, c: Copy): string {
  const names: Record<string, string> = {
    ready: c.running,
    disabled: c.paused,
    shadow: c.isolated,
    unbound: c.unbound,
    'plugin unavailable': c.unavailable,
    'condition met': c.conditionMet,
    'round limit': c.limit,
    'budget exhausted': c.expired,
    'outside grace': c.missed,
    delivered: c.delivered,
    blocked: c.blocked,
    failed: c.failed,
    cancelled: c.cancelled,
    pending: c.pending,
    sending: c.sending,
    received: c.received,
    evaluated: c.evaluated,
    'dry-run': c.previewStatus
  }
  return Object.hasOwn(names, status) ? names[status] : c.needsAttention
}

export function statusColor(status: string): string {
  switch (status) {
    case 'ready':
    case 'delivered':
      return 'text-status-success'
    case 'blocked':
    case 'failed':
      return 'text-destructive'
    case 'shadow':
      return 'text-(--ai-action-accent)'
    case 'dry-run':
      return 'text-theme-accent'
    case 'disabled':
    case 'cancelled':
    case 'evaluated':
    case 'received':
      return 'text-muted-foreground/70'
    default:
      return 'text-status-warning-text'
  }
}
