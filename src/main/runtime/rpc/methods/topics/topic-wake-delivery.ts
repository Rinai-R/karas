import { parseBotAddress } from '../../../../../shared/bot-roster'
import type { TopicEventRecord, TopicMemberRecord } from '../../../../../shared/topics/topic-schema'
import type { TopicWakeMail } from '../../../../topics/topic-wake'
import { readAgentSessionRecordStore } from '../../../orchestration/addressing/session-lineage/structured-session-lineage'
import { resolveOrchestrationParty } from '../../../orchestration/addressing/orchestration-party'
import type { OrcaRuntimeService } from '../../../orca-runtime'
import { routeBotMail } from '../orchestration/messaging/bot-chat-address'

/** Mail from a Topic names no party here; it reads as this computer's own. */
function topicSender(topicId: string) {
  const address = `topic:${topicId}`
  return { address, terminalHandle: null, paneKey: null, orcaSessionId: null }
}

/** Whether an address names a session or terminal that can take mail now. */
function reachable(runtime: OrcaRuntimeService, address: string): string | null {
  const party = resolveOrchestrationParty(address, runtime.getOrchestrationDb())
  if (party.orcaSessionId !== null) {
    return readAgentSessionRecordStore()?.getRecord(party.orcaSessionId) ? party.address : null
  }
  return party.terminalHandle !== null && runtime.getLiveTerminalPaneKey(party.terminalHandle)
    ? party.address
    : null
}

/** Wakes one member as ordinary orchestration mail: a bot by its id, anyone else by the session or
 *  terminal address it joined as. False when no such recipient is here to read it. */
export async function deliverTopicWake(
  runtime: OrcaRuntimeService,
  event: TopicEventRecord,
  member: TopicMemberRecord,
  mail: TopicWakeMail
): Promise<boolean> {
  const sender = topicSender(event.topicId)
  if (member.participantKind === 'bot') {
    const to = parseBotAddress(member.participantId)
      ? member.participantId
      : `bot:${member.participantId}`
    const routed = await routeBotMail(
      { runtime, orchestrationCaller: undefined, recordMutationReceipt: undefined },
      {
        params: { subject: mail.subject, body: mail.body, type: 'status' },
        from: sender.address,
        to,
        sender,
        routing: { run: undefined }
      }
    )
    return 'receipt' in routed
  }
  const to = reachable(runtime, member.participantId)
  if (!to) {
    return false
  }
  const db = runtime.getOrchestrationDb()
  db.insertMessage({
    from: sender.address,
    to,
    subject: mail.subject,
    body: mail.body,
    type: 'status'
  })
  runtime.notifyMessageArrived(to, 'status')
  return true
}
