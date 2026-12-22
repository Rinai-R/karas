import {
  DEFAULT_TRIGGER_PULL_INTERVAL_MS,
  type TriggerPatch,
  type TriggerSourceView,
  type TriggerTemplate
} from '../../../../../shared/automations/trigger-management'
import type { TriggerConfigField } from '../../../../../shared/plugins/contributions/plugin-trigger-contribution'
import { validFieldValue } from '../../../../../shared/plugins/contributions/trigger-config-fields'

const fields = [
  'name',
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
] as const satisfies readonly (keyof TriggerPatch)[]
export type TriggerField = (typeof fields)[number]
type PluginConfig = NonNullable<TriggerPatch['pluginConfig']>
type TriggerSchema = Pick<TriggerTemplate, 'configFields'>
export type TriggerDraft = Partial<Record<Exclude<TriggerField, 'cron'>, string>> & {
  cron?: string | null
  pluginConfig?: Record<string, PluginConfig[string] | null>
}

export function editPluginField(
  draft: TriggerDraft,
  config: PluginConfig | undefined,
  field: TriggerConfigField,
  next: PluginConfig[string] | null
): TriggerDraft {
  const original = config?.[field.key] ?? field.defaultValue ?? null
  const { pluginConfig, ...rest } = draft
  const edits = { ...pluginConfig }
  if (
    next === original ||
    (Array.isArray(next) &&
      Array.isArray(original) &&
      next.length === original.length &&
      next.every((value) => original.includes(value)))
  ) {
    delete edits[field.key]
  } else {
    edits[field.key] = next
  }
  return Object.keys(edits).length ? { ...rest, pluginConfig: edits } : rest
}

export function triggerInterval(
  source: TriggerSourceView,
  template?: TriggerTemplate
): number | undefined {
  if (
    source.config.intervalMs === undefined &&
    template &&
    'transport' in template &&
    template.transport === 'pull'
  ) {
    return DEFAULT_TRIGGER_PULL_INTERVAL_MS
  }
  return source.config.intervalMs
}

export function hasObsoleteFields(source: TriggerSourceView, template?: TriggerSchema): boolean {
  const values = source.config.pluginConfig
  return !!(
    template &&
    values &&
    Object.keys(values).some((key) => !template.configFields?.some((field) => field.key === key))
  )
}

// Field edits survive a host refresh. Only send keys from the latest template.
export function triggerPatch(
  draft: TriggerDraft,
  source: TriggerSourceView,
  template: TriggerSchema | undefined
): TriggerPatch {
  const patch: TriggerPatch = {}
  const { pluginConfig, ...edits } = draft
  if (template && (pluginConfig || hasObsoleteFields(source, template))) {
    const values: PluginConfig = {}
    for (const { key } of template.configFields ?? []) {
      const edit = pluginConfig?.[key]
      const value = edit === undefined ? source.config.pluginConfig?.[key] : edit
      if (value != null) {
        values[key] = value
      }
    }
    patch.pluginConfig = values
  }
  const id = source.templateId ?? source.id
  for (const key of fields) {
    if (
      edits[key] === undefined ||
      (key === 'prNumber' && id !== 'builtin:loop') ||
      (key === 'repository' && id !== 'builtin:loop' && id !== 'builtin:github-stream')
    ) {
      continue
    }
    const value = edits[key]?.trim() ?? ''
    if (key === 'botId' || key === 'cron' || key === 'repository') {
      patch[key] = value || null
    } else if (key === 'name' || key === 'prompt' || key === 'timezone') {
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

export function pluginFieldIssue(
  field: TriggerConfigField,
  value: PluginConfig[string] | null | undefined
): 'requiredField' | 'invalidField' | null {
  if (value == null || value === '') {
    return field.required ? 'requiredField' : null
  }
  return validFieldValue(field, value) ? null : 'invalidField'
}
