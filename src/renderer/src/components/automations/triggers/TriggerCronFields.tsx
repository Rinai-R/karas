import { useId, useMemo } from 'react'
import { CircleAlert, Clock3 } from 'lucide-react'
import { isKnownTimeZone } from '../../../../../shared/automations/scheduling/automation-schedule-calendar'
import { getAutomationCronExpressionFields } from '../../../../../shared/automations/scheduling/automation-schedule-parsing'
import { describeAutomationSchedule } from '../../../../../shared/automations/scheduling/automation-schedules'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { formatMinutesDuration } from '@/i18n/ui-intl-formatters'
import { useIntlLocale, useTranslate } from '@/i18n/use-translate'
import { getAutomationCronFieldLabels } from '../authoring/AutomationCustomCronPanel'
import { formatUiAutomationScheduleDescriptor } from '../details/automation-schedule-label'
import { useTriggerCopy } from './trigger-copy'

export function TriggerCronFields({
  cron,
  timezone,
  change
}: {
  cron: string
  timezone: string
  change: (field: 'cron' | 'timezone', value: string) => void
}): React.JSX.Element {
  const prefix = useId()
  const copy = useTriggerCopy()
  const t = useTranslate()
  const locale = useIntlLocale()
  const zone = timezone.trim()
  const validZone = useMemo(() => isKnownTimeZone(zone), [zone])
  const descriptor = useMemo(() => describeAutomationSchedule(cron), [cron])
  const invalidCron = descriptor.kind === 'invalid'
  const error = invalidCron ? copy.configInvalidCron : !validZone ? copy.configInvalidZone : null
  const preview = useMemo(() => {
    if (descriptor.kind !== 'custom' || descriptor.expression) {
      return formatUiAutomationScheduleDescriptor(descriptor, t, locale)
    }
    const fields = getAutomationCronExpressionFields(cron)
    const [minute, hour] = fields
    // Steps restart each hour or day. Only whole divisions are even intervals.
    if (fields.slice(2).every((field) => field === '*')) {
      const minutes = minute === '*' ? 1 : Number(minute?.match(/^\*\/(\d+)$/)?.[1])
      const hours = Number(hour?.match(/^\*\/(\d+)$/)?.[1])
      if (hour === '*' && 60 % minutes === 0) {
        return `${copy.configEvery} ${formatMinutesDuration(minutes, locale)}`
      }
      if (minute === '0' && 24 % hours === 0) {
        return `${copy.configEvery} ${formatMinutesDuration(hours * 60, locale)}`
      }
    }
    const labels = getAutomationCronFieldLabels(t)
    return fields
      .flatMap((field, i) => (field === '*' ? [] : [`${labels[i]} ${field}`]))
      .join(' · ')
  }, [copy.configEvery, cron, descriptor, locale, t])
  return (
    <>
      <div className="min-w-0 space-y-1.5">
        <Label variant="dialog-field" htmlFor={`${prefix}-cron`}>
          {copy.configExpression}
        </Label>
        <Input
          ref={(input) => input?.setCustomValidity(invalidCron ? copy.configInvalidCron : '')}
          id={`${prefix}-cron`}
          data-testid="trigger-cron"
          aria-invalid={invalidCron}
          aria-describedby={`${prefix}-preview`}
          placeholder="0 9 * * *"
          variant="code"
          className="h-8"
          spellCheck={false}
          maxLength={256}
          required
          value={cron}
          onChange={(event) => change('cron', event.target.value)}
        />
      </div>
      <div className="min-w-0 space-y-1.5">
        <Label variant="dialog-field" htmlFor={`${prefix}-timezone`}>
          {copy.configTimeZone}
        </Label>
        <Input
          ref={(input) => input?.setCustomValidity(validZone ? '' : copy.configInvalidZone)}
          id={`${prefix}-timezone`}
          data-testid="trigger-timezone"
          aria-invalid={!validZone}
          aria-describedby={`${prefix}-preview`}
          placeholder="Europe/Berlin"
          variant="code"
          className="h-8"
          spellCheck={false}
          maxLength={128}
          required
          value={timezone}
          onChange={(event) => change('timezone', event.target.value)}
        />
      </div>
      <p
        id={`${prefix}-preview`}
        data-testid="trigger-schedule-preview"
        role="status"
        className="col-span-full -mt-1 flex items-center gap-1.5 text-xs wrap-anywhere text-muted-foreground"
      >
        {error ? (
          <>
            <CircleAlert className="size-3.5 shrink-0 text-destructive" />
            <span className="text-destructive">{error}</span>
          </>
        ) : (
          <>
            <Clock3 className="size-3.5 shrink-0" />
            <span>
              {preview} · {zone}
            </span>
          </>
        )}
      </p>
    </>
  )
}
