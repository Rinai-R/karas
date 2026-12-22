import type {
  TriggerPatch,
  TriggerSourceView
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

// Field edits survive a host refresh. Merge against the latest snapshot only when sending.
export function triggerPatch(draft: TriggerDraft, source: TriggerSourceView): TriggerPatch {
  const patch: TriggerPatch = {}
  const { pluginConfig, ...edits } = draft
  if (pluginConfig) {
    const values = { ...source.config.pluginConfig }
    for (const [key, value] of Object.entries(pluginConfig)) {
      if (value === null) {
        delete values[key]
      } else {
        values[key] = value
      }
    }
    patch.pluginConfig = values
  }
  for (const key of fields) {
    if (edits[key] === undefined) {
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
