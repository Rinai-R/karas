import { useId, useRef } from 'react'
import { ChevronDown, Clock3 } from 'lucide-react'
import type {
  TriggerPatch,
  TriggerSnapshot,
  TriggerSourceView
} from '../../../../../shared/automations/trigger-management'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue
} from '@/components/ui/select'
import { Textarea } from '@/components/ui/textarea'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { useIntlLocale } from '@/i18n/use-translate'
import { useTriggerCopy } from './trigger-copy'
import { TriggerCronFields } from './TriggerCronFields'
import {
  TriggerDurationField,
  formatTriggerDuration,
  type DurationField
} from './TriggerDurationField'

type Field = Exclude<keyof TriggerPatch, 'enabled'>
export type TriggerDraft = Partial<Record<Exclude<Field, 'cron'>, string>> & {
  cron?: string | null
}

const REPOSITORY_EXAMPLE = 'owner/repo'

// Only send edited fields. A refresh may have changed another field while the form was open.
export function triggerPatch(draft: TriggerDraft, source: TriggerSourceView): TriggerPatch {
  const patch: TriggerPatch = {}
  const keys: Field[] = [
    'botId',
    'repository',
    'prompt',
    'cron',
    'timezone',
    'intervalMs',
    'graceMs',
    'maxRounds',
    'budgetMs',
    'backoff',
    'debounceMs',
    'maxWaitMs',
    'prNumber'
  ]
  for (const key of keys) {
    if (draft[key] === undefined) {
      continue
    }
    const value = draft[key]?.trim() ?? ''
    if (key === 'botId' || key === 'cron' || key === 'repository') {
      patch[key] = value || null
    } else if (key === 'prompt' || key === 'timezone') {
      patch[key] = value
    } else if (key === 'prNumber') {
      patch[key] = value ? Number(value) : null
    } else {
      patch[key] = Number(value)
    }
  }
  if (source.mode === 'schedule') {
    const cron = draft.cron === undefined ? source.config.cron : draft.cron
    if (cron != null) {
      delete patch.intervalMs
    } else {
      delete patch.timezone
      if (patch.intervalMs !== undefined) {
        patch.cron = null
      }
    }
  }
  return patch
}

export function TriggerConfiguration({
  source,
  bots,
  draft,
  setDraft,
  disabled
}: {
  source: TriggerSourceView
  bots: TriggerSnapshot['bots']
  draft: TriggerDraft
  setDraft: React.Dispatch<React.SetStateAction<TriggerDraft>>
  disabled: boolean
}): React.JSX.Element {
  const copy = useTriggerCopy()
  const locale = useIntlLocale()
  const prefix = useId()
  const advanced = useRef<HTMLDivElement>(null)
  const { mode, config, id, shadow } = source
  const github = id === 'builtin:github-stream'
  const value = (key: Field): string => draft[key] ?? String(config[key] ?? '')
  const change = (key: Field, next: string): void => {
    setDraft((current) => {
      const updated = { ...current, [key]: next }
      if (next === String(config[key] ?? '') && !(key === 'cron' && !config.cron)) {
        delete updated[key]
      }
      return updated
    })
  }
  const botId = value('botId')
  const cron = draft.cron === undefined ? config.cron : draft.cron
  const setSchedule = (next: string): void => {
    if (!next) {
      return
    }
    const updated = { ...draft }
    delete updated.cron
    if (next === 'cron') {
      delete updated.intervalMs
      if (!config.cron) {
        updated.cron = ''
      }
    } else {
      delete updated.timezone
      if (config.cron) {
        updated.cron = null
      }
    }
    setDraft(updated)
  }
  const duration = (field: DurationField, label: string): React.JSX.Element => (
    <TriggerDurationField
      key={field}
      field={field}
      label={label}
      disabled={disabled}
      value={value(field)}
      minimum={github && field === 'intervalMs' ? 60_000 : undefined}
      onChange={(next) => change(field, next)}
    />
  )
  const number = (
    field: 'prNumber' | 'maxRounds' | 'backoff',
    label: string,
    max: number
  ): React.JSX.Element => (
    <div className="min-w-0 space-y-1.5">
      <Label variant="dialog-field" htmlFor={`${prefix}-${field}`}>
        {label}
      </Label>
      <Input
        id={`${prefix}-${field}`}
        data-testid={`trigger-${field}`}
        type="number"
        className="h-8"
        min={1}
        max={max}
        step={field === 'backoff' ? 'any' : 1}
        required={field !== 'prNumber' || !!value('repository').trim()}
        value={value(field)}
        onChange={(event) => change(field, event.target.value)}
      />
    </div>
  )
  const interval = Number(value('intervalMs'))
  const debounce = value('debounceMs')
  const maxWait = value('maxWaitMs')
  return (
    <fieldset disabled={disabled} className="@container/config min-w-0">
      <div className="grid min-w-0 grid-cols-1 gap-3 @min-[26rem]/config:grid-cols-2">
        {!shadow && (
          <div className="min-w-0 space-y-1.5">
            <Label variant="dialog-field" htmlFor={`${prefix}-botId`}>
              {copy.configBot}
            </Label>
            <Select
              disabled={disabled}
              value={botId ? `bot:${botId}` : 'none'}
              onValueChange={(next) => change('botId', next === 'none' ? '' : next.slice(4))}
            >
              <SelectTrigger
                id={`${prefix}-botId`}
                data-testid="trigger-botId"
                size="sm"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="none">
                  {bots.length ? copy.configChooseBot : copy.configNoBots}
                </SelectItem>
                {botId && !bots.some((bot) => bot.id === botId) && (
                  <SelectItem value={`bot:${botId}`} disabled>
                    {botId} · {copy.configUnavailable}
                  </SelectItem>
                )}
                {bots.map((bot) => (
                  <SelectItem key={bot.id} value={`bot:${bot.id}`}>
                    <span className="truncate">{bot.name}</span>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        )}
        {mode === 'schedule' && (
          <div className="min-w-0 space-y-1.5">
            <Label variant="dialog-field" id={`${prefix}-schedule`}>
              {copy.configSchedule}
            </Label>
            <ToggleGroup
              aria-labelledby={`${prefix}-schedule`}
              type="single"
              variant="segmented-card"
              size="sm"
              value={cron == null ? 'interval' : 'cron'}
              onValueChange={setSchedule}
              disabled={disabled}
            >
              <ToggleGroupItem value="cron" data-testid="trigger-cron-mode">
                {copy.configCron}
              </ToggleGroupItem>
              <ToggleGroupItem value="interval" data-testid="trigger-interval-mode">
                {copy.configInterval}
              </ToggleGroupItem>
            </ToggleGroup>
          </div>
        )}
        {mode === 'schedule' &&
          (cron != null ? (
            <TriggerCronFields cron={cron} timezone={value('timezone')} change={change} />
          ) : (
            <>
              {duration('intervalMs', copy.configRepeat)}
              <p
                data-testid="trigger-schedule-preview"
                role="status"
                className="flex items-center gap-1.5 self-end text-xs text-muted-foreground @min-[26rem]/config:min-h-8"
              >
                {interval >= 1000 && interval <= 2_147_483_647 && (
                  <>
                    <Clock3 className="size-3.5 shrink-0" />
                    {copy.configEvery} {formatTriggerDuration(interval, locale)}
                  </>
                )}
              </p>
            </>
          ))}
        {mode === 'loop' && duration('intervalMs', copy.configInitialInterval)}
        {(github || mode === 'loop') && (
          <div className="min-w-0 space-y-1.5">
            <Label variant="dialog-field" htmlFor={`${prefix}-repository`}>
              {copy.configRepository}
            </Label>
            <Input
              id={`${prefix}-repository`}
              data-testid="trigger-repository"
              variant="code"
              className="h-8"
              placeholder={REPOSITORY_EXAMPLE}
              maxLength={256}
              required={github ? source.enabled : !!value('prNumber')}
              value={value('repository')}
              onChange={(event) => change('repository', event.target.value)}
            />
          </div>
        )}
        {github && (
          <>
            {duration('intervalMs', copy.configPoll)}
            <p className="flex items-center self-end text-xs text-muted-foreground @min-[26rem]/config:min-h-8">
              {copy.configPollMinimum}
            </p>
          </>
        )}
        {mode === 'loop' && (
          <>
            {number('prNumber', copy.configPrNumber, 2_147_483_647)}
            <p className="col-span-full -mt-1 text-xs text-muted-foreground">
              {copy.configCondition}
            </p>
          </>
        )}
        {!shadow && (
          <div className="col-span-full min-w-0 space-y-1.5">
            <Label variant="dialog-field" htmlFor={`${prefix}-prompt`}>
              {copy.configPrompt}
            </Label>
            <Textarea
              id={`${prefix}-prompt`}
              data-testid="trigger-prompt"
              rows={2}
              required
              maxLength={4000}
              value={value('prompt')}
              onChange={(event) => change('prompt', event.target.value)}
            />
          </div>
        )}
        <div className="col-span-full min-w-0 rounded-lg border border-border/70">
          <Collapsible>
            <CollapsibleTrigger
              type="button"
              variant="summary"
              data-testid="trigger-advanced"
              disabled={disabled}
              onClick={(event) => {
                // Collapsing unmounts the inputs, which would bypass native form validation.
                const invalid = advanced.current?.querySelector<HTMLInputElement>('input:invalid')
                if (invalid) {
                  event.preventDefault()
                  invalid.reportValidity()
                }
              }}
            >
              <span className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
                <span className="text-xs font-medium text-foreground">{copy.configAdvanced}</span>
                {debounce && maxWait && (
                  <span className="text-xs tabular-nums group-data-[state=open]:hidden">
                    {copy.configDebounce} {formatTriggerDuration(Number(debounce), locale)} ·{' '}
                    {copy.configMaxWait} {formatTriggerDuration(Number(maxWait), locale)}
                  </span>
                )}
              </span>
              <ChevronDown className="size-3.5 shrink-0 transition-transform group-data-[state=open]:rotate-180 motion-reduce:transition-none" />
            </CollapsibleTrigger>
            <CollapsibleContent animation="height">
              <div
                ref={advanced}
                className="grid min-w-0 grid-cols-1 gap-3 px-2.5 pt-1 pb-3 @min-[28rem]/config:grid-cols-2 @min-[42rem]/config:grid-cols-3"
              >
                {mode === 'schedule' && duration('graceMs', copy.configGrace)}
                {mode === 'loop' && (
                  <>
                    {number('maxRounds', copy.configRounds, 10_000)}
                    {duration('budgetMs', copy.configBudget)}
                    {number('backoff', copy.configBackoff, 16)}
                  </>
                )}
                {duration('debounceMs', copy.configDebounce)}
                {duration('maxWaitMs', copy.configMaxWait)}
                <p className="col-span-full -mt-1 text-xs text-muted-foreground">
                  {copy.configBatchHint}
                </p>
              </div>
            </CollapsibleContent>
          </Collapsible>
        </div>
      </div>
    </fieldset>
  )
}
