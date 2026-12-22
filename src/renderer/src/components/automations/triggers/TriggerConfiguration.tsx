import { useId } from 'react'
import type {
  TriggerPatch,
  TriggerSnapshot,
  TriggerSourceView
} from '../../../../../shared/automations/trigger-management'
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
import { useTranslate } from '@/i18n/use-translate'

type Field = Exclude<keyof TriggerPatch, 'enabled'>
type NumericField = Exclude<Field, 'botId' | 'prompt' | 'repository' | 'timezone' | 'cron'>
export type TriggerDraft = Partial<Record<Exclude<Field, 'cron'>, string>> & {
  cron?: string | null
}

const SCHEDULE_MODES = { cron: 'Cron', interval: 'Interval' }
const EXAMPLES = { repository: 'owner/repo', cron: '0 9 * * *', timezone: 'Europe/Berlin' }

const NUMBERS = {
  intervalMs: { text: 'Interval (ms)', min: 1000, max: 2147483647 },
  graceMs: { text: 'Grace period (ms)', min: 0, max: 2147483647 },
  maxRounds: { text: 'Max rounds', min: 1, max: 10000 },
  budgetMs: { text: 'Time budget (ms)', min: 1000, max: 2147483647 },
  backoff: { text: 'Backoff (×)', min: 1, max: 16 },
  debounceMs: { text: 'Debounce (ms)', min: 0, max: 60000 },
  maxWaitMs: { text: 'Max wait (ms)', min: 1, max: 300000 },
  prNumber: { text: 'PR #', min: 1, max: Number.MAX_SAFE_INTEGER }
}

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
  const t = useTranslate()
  const prefix = useId()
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
  const number = (key: NumericField): React.JSX.Element => {
    const field = NUMBERS[key]
    const pr = key === 'prNumber'
    return (
      <div className="min-w-0 space-y-2">
        <Label variant="dialog-field" htmlFor={`${prefix}-${key}`}>
          {pr ? (
            <>
              {t('auto.lib.worktreePaletteEvidence.pullRequest', 'Pull request')} ·{' '}
              {t('components.native-chat.automationRun.what.github.pr_closed', 'Closed')}
            </>
          ) : (
            field.text
          )}
        </Label>
        <Input
          id={`${prefix}-${key}`}
          data-testid={`trigger-${key}`}
          type="number"
          className="h-8"
          min={github && key === 'intervalMs' ? 60000 : field.min}
          max={field.max}
          step={key === 'backoff' ? 'any' : 1}
          placeholder={pr ? field.text : undefined}
          required={!pr || !!value('repository').trim()}
          value={value(key)}
          onChange={(event) => change(key, event.target.value)}
        />
      </div>
    )
  }
  return (
    <fieldset
      disabled={disabled}
      className="grid min-w-0 grid-cols-1 gap-3 @min-[30rem]/rail-page:grid-cols-2 @min-[52rem]/rail-page:grid-cols-3"
    >
      {!shadow && (
        <div className="min-w-0 space-y-2">
          <Label variant="dialog-field" htmlFor={`${prefix}-botId`}>
            {t('auto.components.automations.AutomationListFilterMenu.bot', 'Bot')}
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
              className="w-full"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="none">
                {bots.length === 0
                  ? t('components.native-chat.composer.noBots', 'No bots')
                  : t('auto.components.automations.AutomationDetail.precheckNone', 'None')}
              </SelectItem>
              {botId && !bots.some((bot) => bot.id === botId) && (
                <SelectItem value={`bot:${botId}`} disabled>
                  {botId} ·{' '}
                  {t(
                    'auto.components.automations.automationPageParts.runStatusSkippedUnavailable',
                    'Unavailable'
                  )}
                </SelectItem>
              )}
              {bots.map((bot) => (
                <SelectItem key={bot.id} value={`bot:${bot.id}`}>
                  {bot.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      )}
      {mode === 'schedule' && (
        <div className="min-w-0 space-y-2">
          <Label variant="dialog-field" id={`${prefix}-schedule`}>
            {t('auto.components.automations.AutomationEditorDialog.c4b19094c2', 'Schedule')}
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
              {SCHEDULE_MODES.cron}
            </ToggleGroupItem>
            <ToggleGroupItem value="interval" data-testid="trigger-interval-mode">
              {SCHEDULE_MODES.interval}
            </ToggleGroupItem>
          </ToggleGroup>
        </div>
      )}
      {(github || mode === 'loop') && (
        <div className="min-w-0 space-y-2">
          <Label variant="dialog-field" htmlFor={`${prefix}-repository`}>
            {t('auto.components.TaskPage.repository', 'Repository')}
          </Label>
          <Input
            id={`${prefix}-repository`}
            data-testid="trigger-repository"
            variant="code"
            className="h-8"
            placeholder={EXAMPLES.repository}
            maxLength={256}
            required={github ? source.enabled : !!value('prNumber')}
            value={value('repository')}
            onChange={(event) => change('repository', event.target.value)}
          />
        </div>
      )}
      {mode === 'loop' && number('prNumber')}
      {mode === 'schedule' && cron != null && (
        <>
          <div className="min-w-0 space-y-2">
            <Label variant="dialog-field" htmlFor={`${prefix}-cron`}>
              {t(
                'auto.components.automations.AutomationCustomCronPanel.3e3b2c369f',
                'Cron expression'
              )}
            </Label>
            <Input
              id={`${prefix}-cron`}
              data-testid="trigger-cron"
              placeholder={EXAMPLES.cron}
              variant="code"
              className="h-8"
              maxLength={256}
              required
              pattern=".*\S.*"
              value={cron}
              onChange={(event) => change('cron', event.target.value)}
            />
          </div>
          <div className="min-w-0 space-y-2">
            <Label variant="dialog-field" htmlFor={`${prefix}-timezone`}>
              {t('plugins.actionConfirmation.field.timezone', 'timezone')}
            </Label>
            <Input
              id={`${prefix}-timezone`}
              data-testid="trigger-timezone"
              placeholder={EXAMPLES.timezone}
              variant="code"
              className="h-8"
              maxLength={128}
              required
              value={value('timezone')}
              onChange={(event) => change('timezone', event.target.value)}
            />
          </div>
        </>
      )}
      {((mode === 'schedule' && cron == null) || mode === 'loop' || github) && number('intervalMs')}
      {mode === 'schedule' && number('graceMs')}
      {mode === 'loop' && (
        <>
          {number('maxRounds')}
          {number('budgetMs')}
          {number('backoff')}
        </>
      )}
      {number('debounceMs')}
      {number('maxWaitMs')}
      {!shadow && (
        <div className="col-span-full space-y-2">
          <Label variant="dialog-field" htmlFor={`${prefix}-prompt`}>
            {t('auto.components.automations.AutomationEditorDialog.058c23cb3f', 'Prompt')}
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
    </fieldset>
  )
}
