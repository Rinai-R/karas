import { clearedInto } from '../../addressing/session-lineage/structured-session-lineage'
import { getStructuredAgentSessionHost } from '../../../../native-chat/agent-session-wire/host/structured-agent-session-registry'
import { readStructuredAgentSessionRecord } from '../../terminal-authority/structured-sessions/structured-worker-authority'
import type { TurnFailureSettlement } from './worker-turn-failure-settlement'

// History supplies the journal item key. Recheck the live turn and settle in one ordered read.
export async function withFailedJournalTurn(
  sessionId: string,
  requestId: string,
  settle: () => TurnFailureSettlement
): Promise<TurnFailureSettlement> {
  const host = getStructuredAgentSessionHost()
  if (!host) {
    return 'failed'
  }
  const result = await host.history({ sessionId, direction: 'tail', limit: 1 })
  if (!result.ok || host !== getStructuredAgentSessionHost()) {
    return 'failed'
  }
  const latest = result.page.latestTurn
  if (latest === undefined) {
    return 'failed'
  }
  if (latest?.itemId !== requestId || latest.turn.outcome !== 'failure') {
    return 'refused'
  }
  const { journal } = await host.conversation(sessionId)
  return journal.readInOrder(async (reads) => {
    const turn = await reads.newestTurn()
    const current = readStructuredAgentSessionRecord(sessionId)
    if (host !== getStructuredAgentSessionHost() || !current || !turn) {
      return 'failed'
    }
    if (clearedInto(current) || turn.turnId !== latest.turn.turnId || turn.outcome !== 'failure') {
      return 'refused'
    }
    return settle()
  })
}
