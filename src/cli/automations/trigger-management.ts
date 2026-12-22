import type {
  TriggerPatch,
  TriggerRequest,
  TriggerSnapshot
} from '../../shared/automations/trigger-management'
import {
  getPresentNonBlankStringFlag,
  getPresentNonNegativeIntegerFlag,
  getPromptFlag,
  getRequiredPositiveNumber,
  getRequiredStringFlag
} from '../arguments/flags'
import type { CommandHandler, HandlerContext } from '../dispatch/dispatch'
import { getOptionalPositiveIntegerValueFlag } from '../orchestration/numeric-flags'
import { printResult } from '../output/command-result-output'
import { RuntimeClientError } from '../runtime/connection/types'
import { getEnabledFlag } from './automation-handler-flags'

function triggerPatch(flags: HandlerContext['flags']): TriggerPatch {
  const patch: TriggerPatch = {}
  const enabled = getEnabledFlag(flags)
  if (enabled !== undefined) {
    patch.enabled = enabled
  }
  const bot = getPresentNonBlankStringFlag(flags, 'bot')
  if (bot !== undefined) {
    patch.botId = bot === 'none' ? null : bot
  }
  const repo = getPresentNonBlankStringFlag(flags, 'repo')
  if (repo !== undefined) {
    patch.repository = repo === 'none' ? null : repo
  }
  if (flags.has('pr')) {
    patch.prNumber =
      flags.get('pr') === 'none' ? null : getOptionalPositiveIntegerValueFlag(flags, 'pr')
  }
  if (flags.has('prompt')) {
    patch.prompt = getPromptFlag(flags)
  }
  const timezone = getPresentNonBlankStringFlag(flags, 'timezone')
  if (timezone !== undefined) {
    patch.timezone = timezone
  }
  const cron = getPresentNonBlankStringFlag(flags, 'cron')
  if (cron !== undefined) {
    patch.cron = cron === 'none' ? null : cron
  }
  const interval = getOptionalPositiveIntegerValueFlag(flags, 'interval-ms')
  if (interval !== undefined) {
    if (patch.cron) {
      throw new RuntimeClientError('invalid_argument', 'Choose either --cron or --interval-ms.')
    }
    patch.intervalMs = interval
    if (flags.get('id') === 'builtin:schedule') {
      patch.cron = null
    }
  }
  const rounds = getOptionalPositiveIntegerValueFlag(flags, 'max-rounds')
  if (rounds !== undefined) {
    patch.maxRounds = rounds
  }
  const budget = getOptionalPositiveIntegerValueFlag(flags, 'budget-ms')
  if (budget !== undefined) {
    patch.budgetMs = budget
  }
  if (flags.has('backoff')) {
    patch.backoff = getRequiredPositiveNumber(flags, 'backoff')
  }
  const grace = getPresentNonNegativeIntegerFlag(flags, 'grace-ms')
  if (grace !== undefined) {
    patch.graceMs = grace
  }
  const debounce = getPresentNonNegativeIntegerFlag(flags, 'debounce-ms')
  if (debounce !== undefined) {
    patch.debounceMs = debounce
  }
  const maxWait = getOptionalPositiveIntegerValueFlag(flags, 'max-wait-ms')
  if (maxWait !== undefined) {
    patch.maxWaitMs = maxWait
  }
  if (Object.keys(patch).length === 0) {
    throw new RuntimeClientError('invalid_argument', 'Specify at least one trigger setting.')
  }
  return patch
}

function formatSources({ sources, bots }: TriggerSnapshot): string {
  return [
    ...sources.map(
      (s) =>
        `${s.id} (${s.mode}, ${s.enabled ? 'enabled' : 'disabled'}) ${s.description}\n  ${JSON.stringify(s.config)}`
    ),
    `Bots: ${bots.map((bot) => `${bot.name} (${bot.id})`).join(', ') || 'none'}`
  ].join('\n')
}

function formatHealth({ sources, history }: TriggerSnapshot): string {
  return [
    ...sources.map((s) => {
      const last = s.lastAt === null ? 'never' : new Date(s.lastAt).toISOString()
      return `${s.id} ${s.enabled ? 'enabled' : 'disabled'} ${s.health} last=${last} cursor=${s.cursor ?? '-'}`
    }),
    history.length ? 'Recent activity:' : 'No recent activity.',
    ...history.map(
      (h) =>
        `${new Date(h.at).toISOString()} ${h.source} ${h.convKey} count=${h.count} ${h.status}${h.detail ? ` ${h.detail}` : ''}`
    )
  ].join('\n')
}

async function runTriggerCommand(
  { client, json }: HandlerContext,
  request: TriggerRequest,
  format: (snapshot: TriggerSnapshot) => string
): Promise<void> {
  const response = await client.call<TriggerSnapshot>('automation.triggers', request)
  printResult(response, json, (snapshot) =>
    snapshot.result ? `${snapshot.result}\n${format(snapshot)}` : format(snapshot)
  )
}

export const TRIGGER_HANDLERS: Record<string, CommandHandler> = {
  'automations triggers list': (ctx) => runTriggerCommand(ctx, { op: 'list' }, formatSources),
  'automations triggers health': (ctx) => runTriggerCommand(ctx, { op: 'list' }, formatHealth),
  'automations triggers configure': async (ctx) => {
    const id = getRequiredStringFlag(ctx.flags, 'id')
    await runTriggerCommand(
      ctx,
      { op: 'configure', id, patch: triggerPatch(ctx.flags) },
      formatSources
    )
  },
  'automations triggers test': async (ctx) => {
    const id = getRequiredStringFlag(ctx.flags, 'id')
    const key = getPresentNonBlankStringFlag(ctx.flags, 'key')
    const deliver = ctx.flags.get('deliver') === true
    if (deliver && ctx.flags.has('dry-run')) {
      throw new RuntimeClientError('invalid_argument', 'Choose either --dry-run or --deliver.')
    }
    await runTriggerCommand(ctx, { op: 'test', id, key, dryRun: !deliver }, formatHealth)
  }
}
