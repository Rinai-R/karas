import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import { findBotTerminalOwner } from './bot-home-terminal'

type Evidence = Parameters<OrcaRuntimeService['verifyOrchestrationCompatibilityCaller']>[0]

/** The attested terminal behind a call and the Bot whose Home that exact process is, if any. A handle
 *  or pane a caller only names proves neither. */
export function verifiedTerminalCaller(runtime: OrcaRuntimeService, evidence: Evidence) {
  const terminal = runtime.verifyOrchestrationCompatibilityCaller(evidence)
  if (!terminal) {
    return null
  }
  const owner = findBotTerminalOwner(runtime, terminal.terminalHandle)
  return {
    handle: terminal.terminalHandle,
    botId: owner?.incarnation === terminal.processIncarnation ? owner.botId : null
  }
}
