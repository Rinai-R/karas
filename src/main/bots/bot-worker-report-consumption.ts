import { getStructuredAgentSessionHost } from '../native-chat/agent-session-wire/host/structured-agent-session-registry'

/** Provider acceptance time in ms. The caller checks the original mailbox's read and whole offer. */
export async function consumedWorkerReport(
  sessionId: string,
  operationId: string,
  messageId: string
): Promise<number | null> {
  const host = getStructuredAgentSessionHost()
  if (!host) {
    return null
  }
  try {
    // Read the saved session without opening its conversation or waking queued mail.
    const result = await host.deps.journalDatabase.readers.point({
      sessionId,
      operation: { kind: 'whole-mail-accepted-at', operationId, messageId }
    })
    return result.kind === 'whole-mail-accepted-at' && host === getStructuredAgentSessionHost()
      ? result.at
      : null
  } catch {
    // Missing or unreadable journals leave the receipt pending for reconciliation.
    return null
  }
}
