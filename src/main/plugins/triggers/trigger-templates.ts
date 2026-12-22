import {
  validateTriggerConfig,
  type TriggerPatch,
  type TriggerTemplate
} from '../../../shared/automations/trigger-management'
import {
  PLUGIN_TRIGGER_LIMIT,
  pluginTriggerContributionSchema,
  type PluginTriggerContribution
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import type { TriggerDefinition, PluginTriggerDriver } from './trigger-instance'
import type { TriggerCheckpoint } from './trigger-journal'

export const builtinTriggers: TriggerTemplate[] = [
  {
    id: 'builtin:schedule',
    source: 'builtin:schedule',
    mode: 'schedule',
    description: 'Daily review',
    cron: '0 9 * * *',
    graceMs: 3600000,
    eventTypes: ['scheduled'],
    defaultTrusted: true
  },
  {
    id: 'builtin:loop',
    source: 'builtin:loop',
    mode: 'loop',
    description: 'Status watch',
    intervalMs: 60000,
    budgetMs: 3600000,
    maxRounds: 12,
    backoff: 1.5,
    eventTypes: ['round'],
    defaultTrusted: true
  },
  {
    id: 'builtin:github-stream',
    source: 'builtin:github-stream',
    mode: 'stream',
    transport: 'pull',
    description: 'GitHub',
    intervalMs: 300000,
    eventTypes: ['issue', 'pull_request', 'check'],
    configFields: [
      {
        key: 'events',
        label: 'Events',
        type: 'multiselect',
        required: true,
        options: [
          { label: 'Issues', value: 'issue' },
          { label: 'Pull requests', value: 'pull_request' },
          { label: 'Checks', value: 'check' }
        ],
        defaultValue: ['issue', 'pull_request', 'check']
      }
    ],
    debounceMs: 1000,
    maxWaitMs: 5000,
    defaultTrusted: true
  },
  {
    id: 'builtin:feishu-stream',
    source: 'builtin:feishu-stream',
    mode: 'stream',
    transport: 'push',
    description: 'Feishu · Shadow',
    eventTypes: ['message'],
    debounceMs: 500,
    maxWaitMs: 3000,
    defaultTrusted: false
  }
]

export function pluginDefinitions(
  pluginId: string,
  pluginVersion: string,
  contributions: readonly PluginTriggerContribution[],
  driver?: PluginTriggerDriver
): Map<string, TriggerDefinition> {
  if (
    !pluginId ||
    pluginId === 'builtin' ||
    /[:/]/.test(pluginId) ||
    contributions.length > PLUGIN_TRIGGER_LIMIT
  ) {
    throw new Error('Invalid plugin trigger registration')
  }
  const definitions = new Map<string, TriggerDefinition>()
  for (const declaration of contributions) {
    const contribution = pluginTriggerContributionSchema.parse(declaration)
    if (contribution.defaultTrusted) {
      throw new Error('Plugins cannot grant trigger trust')
    }
    contribution.defaultTrusted = false
    const id = `${pluginId}:${contribution.id}`
    if (definitions.has(id)) {
      throw new Error(`Trigger template "${id}" is already registered`)
    }
    const template: TriggerTemplate = { ...contribution, id, pluginId, pluginVersion, shadow: true }
    if (template.mode === undefined || template.mode === 'stream') {
      template.mode = 'stream'
      template.transport ??= 'push'
    }
    definitions.set(id, { template, contribution, driver })
  }
  return definitions
}

export function metadata(template: TriggerTemplate): NonNullable<TriggerCheckpoint['instance']> {
  return {
    templateId: template.id,
    pluginId: template.pluginId,
    pluginVersion: template.pluginVersion,
    mode: template.mode ?? 'stream',
    description: template.description
  }
}

export function triggerDefaults(source: TriggerTemplate): TriggerPatch {
  const common = {
    enabled: false,
    ...(source.configFields && { pluginConfig: validateTriggerConfig(source, undefined, false) }),
    prompt: source.description,
    debounceMs: source.debounceMs ?? 250,
    maxWaitMs: source.maxWaitMs ?? 2000
  }
  switch (source.mode) {
    case 'schedule':
      return {
        ...common,
        cron: source.cron ?? null,
        timezone: source.timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone,
        intervalMs: source.intervalMs ?? 86400000,
        graceMs: source.graceMs ?? 3600000
      }
    case 'loop':
      return {
        ...common,
        intervalMs: source.intervalMs,
        budgetMs: source.budgetMs,
        maxRounds: source.maxRounds,
        backoff: source.backoff ?? 1
      }
    case 'stream':
    case undefined:
      return { ...common, intervalMs: source.intervalMs }
  }
}
