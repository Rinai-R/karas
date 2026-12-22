import type { TriggerSourceView } from '../../../../../shared/automations/trigger-management'
import type { useTriggerCopy } from './trigger-copy'
import { formatTriggerDuration } from './TriggerDurationField'

type Copy = ReturnType<typeof useTriggerCopy>
export function sourceTitle(source: TriggerSourceView, c: Copy): string {
  switch (source.id) {
    case 'builtin:schedule':
      return c.review
    case 'builtin:loop':
      return c.watch
    case 'builtin:github-stream':
      return c.githubName
    case 'builtin:feishu-stream':
      return c.feishuName
    default:
      return source.description
  }
}
export function sourceSummary(source: TriggerSourceView, c: Copy, locale: string): string {
  const { config, mode, id } = source
  if (id === 'builtin:feishu-stream') {
    return c.synthetic
  }
  if (id === 'builtin:github-stream' && !config.repository) {
    return c.repoEmpty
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
  const ms = config.intervalMs
  if (!ms) {
    return c.feed
  }
  const time = formatTriggerDuration(ms, locale)
  return [
    config.repository,
    c.summaryInterval.replace('{time}', time),
    config.maxRounds && c.roundLimit.replace('{count}', String(config.maxRounds))
  ]
    .filter(Boolean)
    .join(' · ')
}
export function statusText(status: string, c: Copy): string {
  const names: Record<string, string> = {
    ready: c.running,
    disabled: c.paused,
    shadow: c.isolated,
    unbound: c.unbound,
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
  return names[status] ?? c.needsAttention
}
export function dotColor(status: string): string {
  if (['ready', 'delivered'].includes(status)) {
    return 'bg-status-success'
  }
  if (['blocked', 'failed'].includes(status)) {
    return 'bg-destructive'
  }
  if (status === 'shadow') {
    return 'bg-chart-2'
  }
  if (status === 'dry-run') {
    return 'bg-chart-4'
  }
  if (['disabled', 'cancelled', 'evaluated', 'received'].includes(status)) {
    return 'bg-muted-foreground/50'
  }
  return 'bg-status-warning'
}
