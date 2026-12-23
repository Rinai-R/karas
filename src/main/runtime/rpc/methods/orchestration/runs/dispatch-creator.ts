import type { DispatchCreator } from '../../../../orchestration/db/dispatch-depth'
import type { RpcCallerScope } from '../../../callers/rpc-caller-scope'
import { dispatchStarterOf } from '../../../../../bots/team-share/dispatch-starter'
import { findBotTerminalOwner } from '../../../../../bots/bot-home-terminal'
import type { OrchestrationCompatibilityCallerAuthority } from '../../../../orchestration/terminal-authority/orchestration-compatibility-authority'
import { OrchestrationError } from '../../../../orchestration/orchestration-error'
import {
  sessionCallerOf,
  type OrchestrationEntryCaller
} from '../../../../orchestration/addressing/orchestration-caller-identity'
import type { OrcaRuntimeService } from '../../../../orca-runtime'
import { orchestrationCallerIdentity } from './run-scope'
import { runtimeChatHost } from '../../../../../external-conversations/external-conversation-chat'

/** The creator a new Dispatch or coordinator Run is made from, with whose work it is
 *  (`dispatchStarterOf`), stamped on the row once: the one place a Run's starter is decided. */
export function startingDispatchCreator(
  runtime: OrcaRuntimeService,
  callerHandle: string | undefined,
  callerSession: OrchestrationEntryCaller | undefined,
  callerScope: RpcCallerScope | undefined,
  authority?: OrchestrationCompatibilityCallerAuthority | null
): DispatchCreator {
  const creator = resolveDispatchCreator(runtime, callerHandle, callerSession)
  const starter = dispatchStarterOf(runtime, runtime.bots.list(), creator, callerScope)
  if (
    authority !== undefined &&
    creator.kind === 'terminal' &&
    !callerSession &&
    !creator.orcaSessionId
  ) {
    const botHome = findBotTerminalOwner(runtime, creator.handle)
    if (botHome) {
      if (
        starter !== 'owner' ||
        (callerScope && callerScope.kind !== 'owner') ||
        authority?.terminalHandle !== creator.handle ||
        authority.paneKey !== creator.paneKey ||
        authority.processIncarnation !== creator.processIncarnation ||
        authority.processIncarnation !== botHome.incarnation
      ) {
        throw new OrchestrationError('consumer_fenced', 'The Bot terminal caller is not current.')
      }
      return { ...creator, starter, botHome }
    }
  }
  return { ...creator, starter }
}

/** Use runtime-attested pane/incarnation for nesting identity; remote attachment matching requires the exact process and params are untrusted. */
export function resolveDispatchCreator(
  runtime: OrcaRuntimeService,
  callerHandle: string | undefined,
  callerSession: OrchestrationEntryCaller | undefined
): DispatchCreator {
  if (!callerHandle) {
    // No declared caller resolves no parent; retain legacy Run-binding depth zero.
    return { kind: 'system' }
  }
  const caller = orchestrationCallerIdentity(runtime, {
    handle: callerHandle,
    session: callerSession,
    paneKey: null
  })
  // A chat's workers report where the turn that started them came from.
  const chatSession = sessionCallerOf(callerSession)
  const seam = runtime.getExternalConversationSeam()
  const chats = runtimeChatHost(runtime)
  const fromConversation = Boolean(
    chatSession && seam?.conversationTurn(chats, chatSession.sessionId)
  )
  const answerDeliveryId = fromConversation
    ? seam?.turnAnswerDeliveryId?.(chats, chatSession!.sessionId)
    : undefined
  const turnSource = fromConversation
    ? { turnSource: 'connector' as const, ...(answerDeliveryId ? { answerDeliveryId } : {}) }
    : {}
  if (caller.terminalHandle === null) {
    // A handle-less session: its Orca session id is its whole identity.
    return caller.orcaSessionId
      ? { kind: 'session', orcaSessionId: caller.orcaSessionId, ...turnSource }
      : { kind: 'system' }
  }
  const authority = runtime.getOrchestrationDispatchAuthority?.(caller.terminalHandle)
  return {
    kind: 'terminal',
    handle: caller.terminalHandle,
    paneKey:
      authority?.paneKey ??
      caller.paneKey ??
      runtime.getTerminalPaneKey(caller.terminalHandle) ??
      undefined,
    processIncarnation: authority?.processIncarnation ?? undefined,
    ...(caller.orcaSessionId ? { orcaSessionId: caller.orcaSessionId } : {}),
    ...turnSource
  }
}
