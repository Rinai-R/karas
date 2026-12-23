import type { Bot } from '../../../../../shared/bot-types'
import {
  BotGuide,
  BotInspect,
  BotKnowledge,
  type PrivateCaller
} from '../../../../../shared/bots/bot-private-params'
import { folderWorkspaceKey } from '../../../../../shared/workspace/identity/workspace-scope'
import { botGuide, botSessionAgent } from '../../../../bots/bot-preamble'
import { findBotTerminalCaller } from '../../../../bots/bot-home-terminal'
import { botOfSession } from '../../../../bots/bot-session-tabs'
import { isBotSessionThreadLinked } from '../../../../bots/bot-chat-replacement'
import { requireStructuredHost } from '../../../../bots/bot-structured-host'
import {
  assertProjectSeparate,
  knowledgeBindings,
  proposalDirectory
} from '../../../../bots/knowledge/bindings'
import { inspectProject, inspectionRoot } from '../../../../bots/knowledge/inspect'
import { runKnowledge, type KnowledgeGrant } from '../../../../bots/knowledge'
import type { BotActingTurn, BotRequestConversation } from '../../../../bots/bot-request-asker'
import type {
  AutomationTriggeredBy,
  BotRequestAsker
} from '../../../../../shared/bots/bot-acts-for'
import { privateHome, privateLaunchMatches } from '../../../../bots/knowledge/private-launch'
import { scopedDirectory } from '../../../../bots/knowledge/scoped-file'
import { readActingSessionRecord } from '../../orchestration/callers/orchestration-session-caller'
import { defineMethod, InvalidArgumentError, notShared, type RpcContext } from '../../core'
import { readBotTurn } from '../orchestration/messaging/bot-turn-read'

type Reading = {
  turn: BotActingTurn
  conversation: BotRequestConversation | null
  actsFor: BotRequestAsker[]
  triggeredBy: AutomationTriggeredBy | null
}

export function localOwnerTurn(
  { turn, conversation, actsFor, triggeredBy }: Reading,
  running: string | undefined
): boolean {
  return (
    !!running &&
    running === turn.turnItemId &&
    turn.typedByOwner === true &&
    !turn.typedByAnother &&
    !turn.automationRun &&
    !turn.readBack &&
    !turn.wokenAt &&
    !turn.actingOnRequestId &&
    !turn.origin &&
    !turn.originPlace &&
    !turn.requestIds.length &&
    !conversation &&
    !triggeredBy &&
    [actsFor, turn.askers, turn.askedBy].every(
      (people) => people.length > 0 && people.every((person) => person.kind === 'owner')
    )
  )
}

function refuse(): never {
  throw new InvalidArgumentError(
    'Unavailable. Use a local private Home chat in an owner turn. Knowledge requires a bound, restricted Pi session or an authorized local debug key.'
  )
}

async function authorize(context: RpcContext, caller: PrivateCaller, knowledge: boolean) {
  const { runtime } = context
  if (
    context.caller?.kind !== 'local-cli' ||
    context.plugin ||
    context.pairedDeviceId !== undefined ||
    (context.callerScope && context.callerScope.kind !== 'owner') ||
    context.orchestrationCaller?.kind === 'peer'
  ) {
    refuse()
  }
  runtime.bots.assertEnabled()
  const bot =
    'sessionId' in caller
      ? botOfSession(runtime.bots, caller.sessionId)
      : runtime.bots.list().find((entry) => entry.id === caller.botId)
  if (!bot || !bot.chatSessionId || !privateHome(bot, bot.chatSessionId)) {
    refuse()
  }
  const id = bot.chatSessionId
  if (
    isBotSessionThreadLinked(runtime, id) ||
    runtime.lookAround.botOfLook(id) ||
    runtime.lookAround.botOfTidyUp(id)
  ) {
    refuse()
  }
  if (bot.projectId && !runtime.listProjects().some((project) => project.id === bot.projectId)) {
    refuse()
  }
  let turnId: string | undefined
  if ('sessionId' in caller) {
    if (id !== caller.sessionId) {
      refuse()
    }
    const { record } = await readActingSessionRecord(
      runtime,
      id,
      knowledge ? 'bots.knowledge' : 'bots.inspect'
    )
    const spawn = record.lease.ownerProcess?.spawnToken
    if (
      !spawn ||
      record.forkedFrom ||
      record.location.wslDistro ||
      record.location.workspaceId !== folderWorkspaceKey(bot.folderWorkspaceId)
    ) {
      refuse()
    }
    const scoped = record.provider === 'pi' && privateLaunchMatches(bot, id, caller.proof, spawn)
    if (!scoped && (knowledge || caller.proof !== spawn)) {
      refuse()
    }
    const reads = await (await requireStructuredHost(runtime)).journalReads(id)
    const reading = await readBotTurn(runtime, runtime.getOrchestrationDb(), id)
    turnId = (await reads.runningTurn({ root: true }))?.item.itemId
    if (!localOwnerTurn(reading, turnId)) {
      refuse()
    }
  } else if (context.orchestrationCaller || !knowledge) {
    refuse()
  }
  const grants = knowledge
    ? await knowledgeBindings(bot, 'debugKey' in caller ? caller.debugKey : undefined)
    : []
  if (knowledge && grants.length === 0) {
    refuse()
  }
  return { bot, grants, scope: JSON.stringify([bot.id, id, bot.projectId, turnId, grants]) }
}

async function privateRequest<T>(
  context: RpcContext,
  caller: PrivateCaller,
  knowledge: boolean,
  perform: (bot: Bot, grants: KnowledgeGrant[]) => Promise<T>
) {
  try {
    const access = await authorize(context, caller, knowledge)
    const result = await perform(access.bot, access.grants)
    if (knowledge && 'sessionId' in caller) {
      await context.runtime.bots.protectKnowledgeHistory(access.bot.id, caller.sessionId)
    }
    if (access.scope !== (await authorize(context, caller, knowledge)).scope) {
      refuse()
    }
    return result
  } catch {
    // File errors can contain the host path. Never forward them through the dispatcher.
    return refuse()
  }
}

export const BOT_PRIVATE_METHODS = [
  defineMethod({
    name: 'bots.guide',
    ...notShared('workspace'),
    params: BotGuide,
    handler: async ({ topic, sessionId, botToken }, context) => {
      const { runtime, pairedDeviceId } = context
      if (botToken !== undefined) {
        if (
          sessionId !== undefined ||
          context.caller?.kind !== 'local-cli' ||
          context.plugin ||
          pairedDeviceId !== undefined ||
          (context.callerScope && context.callerScope.kind !== 'owner')
        ) {
          throw new InvalidArgumentError('Use the bot’s own local terminal Home.')
        }
        const caller = findBotTerminalCaller(runtime, botToken)
        const bot = caller && runtime.bots.list().find((entry) => entry.id === caller.botId)
        if (!bot) {
          throw new InvalidArgumentError('This bot terminal is no longer active.')
        }
        return { text: botGuide(topic, bot.agent) }
      }
      const host = sessionId && !pairedDeviceId ? await requireStructuredHost(runtime) : null
      const provider =
        host && sessionId ? host.deps.store.getConversation(sessionId)?.provider : undefined
      return { text: botGuide(topic, botSessionAgent('codex', provider)) }
    }
  }),
  defineMethod({
    name: 'bots.knowledge',
    ...notShared('workspace'),
    params: BotKnowledge,
    handler: ({ caller, request }, context) =>
      privateRequest(context, caller, true, (bot, grants) =>
        runKnowledge(grants, request, proposalDirectory(bot))
      )
  }),
  defineMethod({
    name: 'bots.inspect',
    ...notShared('workspace'),
    params: BotInspect,
    handler: ({ caller, request }, context) =>
      privateRequest(context, caller, false, async (bot) => {
        const { runtime } = context
        const project = runtime.listProjects().find((entry) => entry.id === bot.projectId)
        if (!project) {
          refuse()
        }
        const scope = inspectionRoot(project, runtime.listRepos(), request.member)
        const root = await scopedDirectory(scope.root)
        await assertProjectSeparate(root)
        return inspectProject({ ...scope, root }, request)
      })
  })
] as const
