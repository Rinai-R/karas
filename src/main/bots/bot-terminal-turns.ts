import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { mailTakerKey } from '../runtime/orchestration/db/messages/mail-taker'
import { terminalPhaseInTurn } from '../runtime/orchestration/terminal-authority/release/worker-auto-release-activity'

/** A terminal Home's turns, from its agent's hooks: no journal says which mail a turn answered, so
 *  each end decides every request this Home has read and not answered. */
export function watchBotTerminalTurns(
  runtime: OrcaRuntimeService,
  botId: string,
  { handle, paneKey }: { handle: string; paneKey: string }
) {
  const ended = () => {
    if (
      runtime.getLiveTerminalPaneKey(handle) === paneKey &&
      terminalPhaseInTurn(runtime.agentTransitions.phaseOf(paneKey))
    ) {
      return
    }
    runtime.questionReconciler?.terminalChanged(mailTakerKey({ kind: 'terminal', handle }), false)
    settleBotTerminalHandoffs(runtime, botId)
  }
  const unsubscribe = runtime.agentTransitions.subscribe((change) => {
    if (change.kind === 'moved' && change.paneKey === paneKey) {
      ended()
    }
  })
  return { ended, stop: unsubscribe }
}

/** The process ended, which ends whatever turn it was in. `retired`: no later process continues its
 *  conversation, so a Worker still running brings that conversation nothing back. */
export function endBotTerminalTurns(
  runtime: OrcaRuntimeService,
  botId: string,
  handle: string,
  retired: boolean
): void {
  runtime.questionReconciler?.terminalChanged(mailTakerKey({ kind: 'terminal', handle }), false)
  settleBotTerminalHandoffs(runtime, botId, retired)
}

function settleBotTerminalHandoffs(
  runtime: OrcaRuntimeService,
  botId: string,
  retired = false
): void {
  void import('../runtime/rpc/methods/orchestration/messaging/bot-terminal-request-outcome')
    .then(({ settleBotTerminalRequests }) => settleBotTerminalRequests(runtime, botId, retired))
    .catch(() => console.warn('[bots] Could not settle a terminal Home request.'))
}
