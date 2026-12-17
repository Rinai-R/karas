import { parseBotAddress } from '../../../../../shared/bot-roster'
import type { TopicEventRecord, TopicMemberRecord } from '../../../../../shared/topics/topic-schema'
import type { TopicWakeMail } from '../../../../topics/topic-wake'
import { readAgentSessionRecordStore } from '../../../orchestration/addressing/session-lineage/structured-session-lineage'
import { resolveOrchestrationParty } from '../../../orchestration/addressing/orchestration-party'
import {
  lookupOrcaAgentSession,
  structuredSessionMailReach
} from '../../../orchestration/mailbox/routing/structured-session-mail-address'
import type { OrcaRuntimeService } from '../../../orca-runtime'
import { routeBotMail } from '../orchestration/messaging/bot-chat-address'

export type TopicWakeRuntime = Parameters<typeof routeBotMail>[0]['runtime'] &
  Pick<
    OrcaRuntimeService,
    | 'ensureStructuredAgentSessionHost'
    | 'getOrchestrationDb'
    | 'getLiveTerminalPaneKey'
    | 'notifyMessageArrived'
  >

/** Mail from a Topic names no party here; it reads as this computer's own. */
function topicSender(topicId: string) {
  const address = `topic:${topicId}`
  return { address, terminalHandle: null, paneKey: null, orcaSessionId: null }
}

/** The mailbox a member reads now: a session whose mail reaches its live run on this host, or a
 *  live terminal. Closed, other-host and unknown sessions and dead terminals have none. */
async function liveMailbox(runtime: TopicWakeRuntime, address: string): Promise<string | null> {
  const db = runtime.getOrchestrationDb()
  const party = resolveOrchestrationParty(address, db)
  if (party.orcaSessionId !== null) {
    // The session store opens lazily; a wake may be the first thing that needs it.
    await runtime.ensureStructuredAgentSessionHost().catch(() => undefined)
    const store = readAgentSessionRecordStore()
    const found = store ? lookupOrcaAgentSession(store, party.orcaSessionId) : null
    return store &&
      found?.kind === 'found' &&
      structuredSessionMailReach(store, found.record, db).kind === 'reachable'
      ? party.address
      : null
  }
  return party.terminalHandle !== null && runtime.getLiveTerminalPaneKey(party.terminalHandle)
    ? party.address
    : null
}

/** Wakes one member as ordinary orchestration mail: a bot by its id, anyone else at the session or
 *  terminal address it joined as. False, with nothing stored, when no one is there to read it. */
export async function deliverTopicWake(
  runtime: TopicWakeRuntime,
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
  const to = await liveMailbox(runtime, member.participantId)
  if (!to) {
    return false
  }
  runtime.getOrchestrationDb().insertMessage({
    from: sender.address,
    to,
    subject: mail.subject,
    body: mail.body,
    type: 'status'
  })
  runtime.notifyMessageArrived(to, 'status')
  return true
}
