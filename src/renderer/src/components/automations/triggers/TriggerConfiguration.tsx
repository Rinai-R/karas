import { useId, useRef } from 'react'
import { ChevronRight, Clock3, LockKeyhole } from 'lucide-react'
import { parseGitHubRepositorySlug } from '../../../../../shared/github/repositories/repository-slug'
import type {
  TriggerTemplate,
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
import {
  editPluginField,
  triggerInterval,
  type TriggerDraft,
  type TriggerField
} from './trigger-draft'
import { TriggerPluginField } from './TriggerPluginField'

export function TriggerConfiguration({
  source,
  template,
  bots,
  draft,
  setDraft,
  disabled
}: {
  source: TriggerSourceView
  template?: TriggerTemplate
  bots: TriggerSnapshot['bots']
  draft: TriggerDraft
  setDraft: React.Dispatch<React.SetStateAction<TriggerDraft>>
  disabled: boolean
}): React.JSX.Element {
  const copy = useTriggerCopy()
  const locale = useIntlLocale()
  const prefix = useId()
  const advanced = useRef<HTMLDivElement>(null)
  const { mode, config, shadow } = source
  const templateId = source.templateId ?? source.id
  const github = templateId === 'builtin:github-stream'
  const watch = templateId === 'builtin:loop'
  const feishu = templateId === 'builtin:feishu-stream'
  const saved = (key: TriggerField): string =>
    String((key === 'intervalMs' ? triggerInterval(source, template) : config[key]) ?? '')
  const value = (key: TriggerField): string => draft[key] ?? saved(key)
  const change = (key: TriggerField, next: string): void => {
    setDraft((current) => {
      const updated = { ...current, [key]: next }
      if (next === saved(key) && !(key === 'cron' && !config.cron)) {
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
  const repository = value('repository').trim()
  const invalidRepo = !!repository && !parseGitHubRepositorySlug(repository)
  const prompt = value('prompt')
  return (
    <fieldset disabled={disabled} className="@container/config min-w-0">
      <div className="grid min-w-0 grid-cols-2 gap-3 @max-[18rem]/config:grid-cols-1">
        {!shadow && (
          <div className="col-span-full flex min-w-0 items-center justify-between gap-3 border-b border-border pb-4">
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
                className="w-auto max-w-3/4 min-w-40"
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
        {shadow && (
          <div className="col-span-full space-y-1.5 rounded-md bg-muted/50 p-3 text-xs text-muted-foreground">
            <p className="flex items-center gap-1.5 font-medium text-foreground">
              <LockKeyhole className="size-3.5" />
              {copy.shadowMode}
            </p>
            {feishu && <p>{copy.synthetic}</p>}
            <p>{copy.shadowNote}</p>
          </div>
        )}
        {mode === 'schedule' && (
          <div className="col-span-full min-w-0 space-y-1.5">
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
                className="flex min-h-8 items-center gap-1.5 self-end text-xs text-muted-foreground"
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
        {mode === 'loop' && (
          <>
            {duration('intervalMs', copy.configInitialInterval)}
            {number('maxRounds', copy.configRounds, 10_000)}
            {duration('budgetMs', copy.configBudget)}
            {watch && number('prNumber', copy.configPrNumber, 2_147_483_647)}
          </>
        )}
        {(github || watch) && (
          <div className="col-span-full min-w-0 space-y-1.5">
            <Label variant="dialog-field" htmlFor={`${prefix}-repository`}>
              {copy.configRepository}
            </Label>
            <Input
              id={`${prefix}-repository`}
              data-testid="trigger-repository"
              variant="code"
              className="h-8"
              placeholder="acme/service"
              aria-invalid={invalidRepo}
              ref={(input) => input?.setCustomValidity(invalidRepo ? copy.invalidRepo : '')}
              maxLength={256}
              required={github ? source.enabled : !!value('prNumber')}
              value={value('repository')}
              onChange={(event) => change('repository', event.target.value)}
            />
            {invalidRepo && <p className="text-xs text-destructive">{copy.invalidRepo}</p>}
          </div>
        )}
        {watch && (
          <p className="col-span-full -mt-1 text-xs text-muted-foreground">
            {copy.configCondition}
          </p>
        )}
        {template?.configFields?.map((field) => (
          <TriggerPluginField
            key={field.key}
            disabled={disabled}
            field={
              github && field.key === 'events'
                ? {
                    ...field,
                    label: copy.events,
                    options: field.options?.map((option) => ({
                      ...option,
                      label:
                        option.value === 'issue' ||
                        option.value === 'check' ||
                        option.value === 'pull_request'
                          ? copy[option.value]
                          : option.label
                    }))
                  }
                : field
            }
            value={
              draft.pluginConfig?.[field.key] !== undefined
                ? draft.pluginConfig[field.key]
                : (config.pluginConfig?.[field.key] ?? field.defaultValue)
            }
            onChange={(next) =>
              setDraft((current) => editPluginField(current, config.pluginConfig, field, next))
            }
          />
        ))}
        {(github || (template && 'transport' in template && template.transport === 'pull')) && (
          <>
            {duration('intervalMs', copy.configPoll)}
            {github && (
              <p className="flex items-center self-end text-xs text-muted-foreground">
                {copy.configPollMinimum}
              </p>
            )}
          </>
        )}
        {!shadow && (
          <div className="col-span-full mt-1 min-w-0 space-y-1.5 border-t border-border pt-4">
            <div className="flex items-center justify-between">
              <Label variant="dialog-field" htmlFor={`${prefix}-prompt`}>
                {copy.configPrompt}
              </Label>
              <span className="text-2xs text-muted-foreground tabular-nums">
                {prompt.length} / 4000
              </span>
            </div>
            <Textarea
              id={`${prefix}-prompt`}
              data-testid="trigger-prompt"
              rows={3}
              className="h-22 resize-none"
              required
              maxLength={4000}
              aria-invalid={!prompt.trim()}
              ref={(input) => input?.setCustomValidity(prompt.trim() ? '' : copy.invalidPrompt)}
              value={prompt}
              onChange={(event) => change('prompt', event.target.value)}
            />
            {!prompt.trim() && <p className="text-xs text-destructive">{copy.invalidPrompt}</p>}
          </div>
        )}
        <div className="col-span-full mt-1 min-w-0 border-t border-border">
          <Collapsible
            defaultOpen={
              draft.graceMs !== undefined ||
              draft.debounceMs !== undefined ||
              draft.maxWaitMs !== undefined ||
              draft.backoff !== undefined
            }
          >
            <CollapsibleTrigger
              type="button"
              variant="summary"
              className="-mx-2.5 min-h-11 w-[calc(100%+1.25rem)] justify-start"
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
              <ChevronRight className="size-3.5 shrink-0 transition-transform group-data-[state=open]:rotate-90 motion-reduce:transition-none" />
              <span className="shrink-0 text-xs font-medium text-foreground">
                {copy.configAdvanced}
              </span>
              {debounce && maxWait && (
                <span className="ml-auto text-2xs tabular-nums group-data-[state=open]:hidden">
                  {copy.configDebounce} {Number(debounce) / 1000}
                  {copy.unitSecond} · {copy.configMaxWait} {Number(maxWait) / 1000}
                  {copy.unitSecond}
                </span>
              )}
            </CollapsibleTrigger>
            <CollapsibleContent animation="height">
              <div
                ref={advanced}
                className="grid min-w-0 grid-cols-2 gap-3 pt-1 pb-3 @max-[18rem]/config:grid-cols-1"
              >
                {duration('debounceMs', copy.configDebounce)}
                {duration('maxWaitMs', copy.configMaxWait)}
                {mode === 'schedule' && duration('graceMs', copy.configGrace)}
                {mode === 'loop' && number('backoff', copy.configBackoff, 16)}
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
