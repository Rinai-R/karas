import { randomUUID } from 'node:crypto'
import { isDeepStrictEqual } from 'node:util'
import type * as z from 'zod'
import { supportsBotTui } from '../../../../shared/bot-types'
import {
  BotOwnerConfirmation,
  type BotCreateParams,
  type BotUpdateParams
} from '../../../../shared/rpc-contract/bots-params'
import { isPersonRpcCaller } from '../callers/rpc-caller-identity'
import { defineMethod, InvalidArgumentError, notShared, type RpcContext } from '../core'

type Request = z.infer<typeof BotOwnerConfirmation>
type Runtime = RpcContext['runtime']
type Prompt = (
  request: Request,
  signal: AbortSignal
) => Promise<'allowed' | 'cancelled' | 'unavailable'>
type Grant = { request: Request; expiresAt: number }
const prompts = new WeakMap<Runtime, Prompt>()
const pending = new WeakSet<Runtime>()
const grants = new WeakMap<Runtime, Map<string, Grant>>()
const REQUIRED = 'owner_confirmation_required'

export function installBotOwnerPrompt(runtime: Runtime, prompt: Prompt): void {
  prompts.set(runtime, prompt)
}

function requireLocalCli(context: RpcContext): void {
  if (
    context.caller?.kind !== 'local-cli' ||
    context.callerScope?.kind !== 'owner' ||
    context.pairedDeviceId !== undefined ||
    context.plugin !== undefined ||
    context.clientKind !== undefined
  ) {
    throw new InvalidArgumentError(REQUIRED)
  }
}

export const BOT_OWNER_CONFIRM_METHOD = defineMethod({
  name: 'bots.owner.confirm',
  ...notShared('settings-write'),
  params: BotOwnerConfirmation,
  handler: async (request, context) => {
    requireLocalCli(context)
    const { runtime } = context
    const prompt = prompts.get(runtime)
    if (!prompt || pending.has(runtime)) {
      throw new InvalidArgumentError(REQUIRED)
    }
    if (request.method === 'bots.create') {
      runtime.bots.assertEnabled()
      if (request.params.surface === 'tui' && !supportsBotTui(request.params.agent ?? 'claude')) {
        throw new InvalidArgumentError('unsupported_tui_agent')
      }
    } else {
      const { botId, updates, confirmClose, expectedGeneration } = request.params
      const bot = runtime.bots.list().find((entry) => entry.id === botId)
      if (!bot) {
        throw new InvalidArgumentError('bot_not_found')
      }
      if ('launch' in updates) {
        if (bot.surface !== 'tui') {
          throw new InvalidArgumentError('conflict')
        }
        if (!confirmClose) {
          throw new InvalidArgumentError('close_required')
        }
        // A model or effort change carries the rest of the existing options through unchanged.
        const { effort: _prior, ...kept } = bot.launch?.options ?? {}
        const { effort: _next, ...requested } = updates.launch.options ?? {}
        if (!isDeepStrictEqual(kept, requested)) {
          throw new InvalidArgumentError('Only model and effort can change with bot set.')
        }
      } else if (updates.surface === 'tui' && !supportsBotTui(bot.agent)) {
        throw new InvalidArgumentError('unsupported_tui_agent')
      }
      if (
        (confirmClose || expectedGeneration !== undefined) &&
        expectedGeneration !== (bot.generation ?? 0)
      ) {
        throw new InvalidArgumentError('conflict')
      }
    }
    const timeout = AbortSignal.timeout(90_000)
    const signal = context.signal ? AbortSignal.any([timeout, context.signal]) : timeout
    pending.add(runtime)
    try {
      const answer = await prompt(request, signal)
      if (signal.aborted || answer === 'unavailable') {
        throw new InvalidArgumentError(REQUIRED)
      }
      if (answer !== 'allowed') {
        throw new InvalidArgumentError('owner_confirmation_declined')
      }
      const approved = grants.get(runtime) ?? new Map<string, Grant>()
      const now = Date.now()
      for (const [key, grant] of approved) {
        if (grant.expiresAt <= now) {
          approved.delete(key)
        }
      }
      const ownerConfirmation = randomUUID()
      approved.set(ownerConfirmation, { request, expiresAt: now + 30_000 })
      grants.set(runtime, approved)
      return { ownerConfirmation }
    } finally {
      pending.delete(runtime)
    }
  }
})

export function requireBotOwner(
  method: Request['method'],
  input: (BotCreateParams | BotUpdateParams) & { ownerConfirmation?: string },
  context: RpcContext
): void {
  if (isPersonRpcCaller(context) && context.callerScope?.kind !== 'bot-share') {
    if (context.caller?.kind === 'desktop' && context.pairedDeviceId === undefined) {
      return
    }
    if (
      context.caller?.kind === 'paired-device' &&
      context.caller.deviceId === context.pairedDeviceId &&
      (context.callerScope?.kind === 'mobile' || context.callerScope?.kind === 'runtime-paired')
    ) {
      return
    }
  }
  requireLocalCli(context)
  const { ownerConfirmation, ...params } = input
  const approved = grants.get(context.runtime)
  if (!ownerConfirmation || !approved) {
    throw new InvalidArgumentError(REQUIRED)
  }
  const grant = approved.get(ownerConfirmation)
  approved.delete(ownerConfirmation)
  if (
    !grant ||
    grant.expiresAt <= Date.now() ||
    !isDeepStrictEqual(grant.request, { method, params })
  ) {
    throw new InvalidArgumentError(REQUIRED)
  }
}
