import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type {
  BotHomeCommand,
  BotHomeResults
} from '../runtime/orchestration/db/bot-home/event-types'

/** Run on the orchestration worker connection so read, claim and ack see current worker facts. */
export function inboxStore<C extends BotHomeCommand>(
  runtime: OrcaRuntimeService,
  command: C
): Promise<BotHomeResults[C['kind']]> {
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: the private worker replies with the matching command's result.
  return runtime.workerReports(runtime.getOrchestrationDb(), {
    kind: 'botHome',
    command
  }) as Promise<BotHomeResults[C['kind']]>
}
