import {
  readInjectedAgentSessionId,
  readInjectedBotToken
} from '../../shared/agent-session/lifecycle/launch/agent-session-caller-env'
import { BotSurfaceSchema, supportsBotTui, type Bot, type BotSurface } from '../../shared/bot-types'
import type { BotCreateParams, BotUpdateParams } from '../../shared/rpc-contract/bots-params'
import { getPresentNonNegativeIntegerFlag, getRequiredStringFlag } from '../arguments/flags'
import type { HandlerContext } from '../dispatch/dispatch'
import { printResult } from '../output/command-result-output'
import type { RuntimeClient } from '../runtime/client'
import { RuntimeClientError } from '../runtime/connection/types'

export function closeOptions(flags: HandlerContext['flags']) {
  const confirmClose = flags.has('confirm-close')
  const expectedGeneration = getPresentNonNegativeIntegerFlag(flags, 'expected-generation')
  if (confirmClose && expectedGeneration === undefined) {
    throw new RuntimeClientError('invalid_argument', '--confirm-close needs --expected-generation.')
  }
  return {
    ...(confirmClose ? { confirmClose } : {}),
    ...(expectedGeneration !== undefined ? { expectedGeneration } : {})
  }
}

export function surfaceFlag(flags: HandlerContext['flags']): BotSurface {
  const value = BotSurfaceSchema.safeParse(getRequiredStringFlag(flags, 'surface'))
  if (!value.success) {
    throw new RuntimeClientError('invalid_argument', '--surface must be chat or tui.')
  }
  return value.data
}

export async function surfaceHost(client: RuntimeClient) {
  const response = await client.call<{ bots: Bot[]; botTui?: boolean }>('bots.list')
  if (response.result.botTui !== true) {
    throw new RuntimeClientError(
      'incompatible_runtime',
      'Update the Karas host to use bot Home surfaces.'
    )
  }
  return response
}

type OwnerChange =
  | { method: 'bots.create'; params: Pick<BotCreateParams, 'name' | 'agent' | 'surface'> }
  | { method: 'bots.update'; params: BotUpdateParams }

function surfaceState(bot: Bot) {
  return { surface: bot.surface ?? 'chat', generation: bot.generation ?? 0 }
}

export async function explainSwitchError(
  client: RuntimeClient,
  botId: string,
  error: RuntimeClientError
): Promise<never> {
  const current = (await surfaceHost(client)).result.bots.find((entry) => entry.id === botId)
  if (!current) {
    throw error
  }
  const state = surfaceState(current)
  const reason = error.message
  const activity = current.homeState ? ` Home is ${current.homeState.phase}.` : ''
  const advice =
    reason === 'close_required'
      ? `Review active work and unsent input, then repeat with --confirm-close --expected-generation ${state.generation}.`
      : 'Review the current Home before trying again.'
  throw new RuntimeClientError(
    reason,
    `${reason} (${state.surface}, generation ${state.generation}).${activity} ${advice}`,
    { reason, botId, ...state, homeState: current.homeState }
  )
}

export async function applyOwnerChange(
  { client, json }: HandlerContext,
  change: OwnerChange
): Promise<void> {
  if (client.isRemote || readInjectedBotToken() || readInjectedAgentSessionId()) {
    throw new RuntimeClientError(
      'owner_confirmation_required',
      'Use a local owner terminal and approve the request in Karas. Bots can propose a bot with --offer.'
    )
  }
  const host = await surfaceHost(client)
  if (change.method === 'bots.update') {
    const { botId, updates } = change.params
    const bot = host.result.bots.find((entry) => entry.id === botId)
    if (!bot) {
      throw new RuntimeClientError('bot_not_found', `No bot with ID ${botId}.`)
    }
    if (updates.surface === 'tui' && !supportsBotTui(bot.agent)) {
      throw new RuntimeClientError('invalid_argument', `${bot.agent} cannot use a terminal Home.`)
    }
  }
  const preflightRuntimeId = host._meta.runtimeId
  try {
    const approval = await client.call<{ ownerConfirmation: string }>(
      'bots.owner.confirm',
      change,
      {
        timeoutMs: 95_000,
        preflightRuntimeId
      }
    )
    const { ownerConfirmation } = approval.result
    if (!ownerConfirmation) {
      throw new RuntimeClientError('owner_confirmation_required', 'Approve this change in Karas.')
    }
    const response = await client.call<{ bot: Bot }>(
      change.method,
      { ...change.params, ownerConfirmation },
      { preflightRuntimeId }
    )
    const { bot } = response.result
    const state = surfaceState(bot)
    printResult({ ...response, result: { bot, ...state } }, json, () => {
      if (change.method === 'bots.update' && change.params.updates.launch) {
        const model = bot.launch?.model ?? 'the default model'
        const effort = bot.launch?.options?.effort ?? 'default'
        return `Updated ${bot.name} to use ${model} (effort ${effort}), generation ${state.generation}.`
      }
      const action = change.method === 'bots.create' ? 'Created' : 'Updated'
      return `${action} ${bot.name} (${bot.id}) with ${state.surface} Home, generation ${state.generation}.`
    })
  } catch (error) {
    if (!(error instanceof RuntimeClientError)) {
      throw error
    }
    if (error.message === 'owner_confirmation_required') {
      throw new RuntimeClientError(
        error.message,
        'Open Karas on this computer and approve this request in a visible window.'
      )
    }
    if (error.message === 'owner_confirmation_declined') {
      throw new RuntimeClientError(error.message, 'The owner declined the request in Karas.')
    }
    if (
      change.method === 'bots.update' &&
      (error.message === 'close_required' || error.message === 'conflict')
    ) {
      await explainSwitchError(client, change.params.botId, error)
    }
    throw error
  }
}
