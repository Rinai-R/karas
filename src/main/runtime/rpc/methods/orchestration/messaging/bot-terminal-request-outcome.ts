import { inboxStore } from '../../../../../bots/bot-home-inbox-store'
import type { OrcaRuntimeService } from '../../../../orca-runtime'
import { ensureSenderRecords, tellSender } from './bot-request-sender-notice'

/** A terminal Home's turn ended: the handoffs it answered are over, and each one it read and left
 *  unanswered reaches its sender once. Questions are the reconciler's, by who took them. */
export async function settleBotTerminalRequests(
  runtime: OrcaRuntimeService,
  botId: string,
  retired: boolean
): Promise<void> {
  const ids = await inboxStore(runtime, { kind: 'turnEnded', botId, retired })
  const db = runtime.getOrchestrationDb()
  const requests = ids.map((id) => db.getMessageById(id))
  await ensureSenderRecords(runtime, requests)
  for (const request of requests) {
    if (request) {
      tellSender(runtime, db, request, 'unanswered', 'ended')
    }
  }
}
