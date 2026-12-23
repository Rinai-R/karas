import { parseBotAddress } from '../../../../../shared/bot-roster'
import { parseExecutionHostId } from '../../../../../shared/execution-host/execution-host'
import {
  deliverPeerMail,
  peerMailMessageId,
  peerMailPairing,
  peerMailSenderLabel,
  requirePeerMailServer
} from '../../../orchestration/federation/peer-mail/peer-mail-delivery'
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
    | 'ensureOrchestrationPeerMailRelay'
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

function recipient(member: TopicMemberRecord): string {
  return member.participantKind === 'bot' && !parseBotAddress(member.participantId)
    ? `bot:${member.participantId}`
    : member.participantId
}

function topicMessageId(event: TopicEventRecord, member: TopicMemberRecord): string {
  return peerMailMessageId({
    callerFingerprint: JSON.stringify([event.topicId, event.id]),
    requestId: JSON.stringify([member.hostId, member.participantKind, member.participantId])
  })
}

async function sendRemoteWake(
  runtime: TopicWakeRuntime,
  event: TopicEventRecord,
  member: TopicMemberRecord,
  mail: TopicWakeMail
): Promise<true | 'offline' | 'unreachable'> {
  const parsed = parseExecutionHostId(member.hostId)
  const selector = parsed?.kind === 'runtime' ? parsed.environmentId : member.hostId
  const db = runtime.getOrchestrationDb()
  const sender = topicSender(event.topicId)
  try {
    const server = await requirePeerMailServer(
      runtime,
      selector,
      member.participantKind === 'bot',
      'status'
    )
    if (runtime.getOrchestrationDb() !== db || server.environmentId !== selector) {
      return 'unreachable'
    }
    const conversation = db.openHomePeerMailConversation({
      environmentId: server.environmentId,
      peerFingerprint: peerMailPairing(server),
      localParty: sender.address,
      localPaneKey: null
    })
    const id = topicMessageId(event, member)
    await deliverPeerMail(runtime, server, conversation, {
      id,
      to: recipient(member),
      type: 'status',
      senderLabel: peerMailSenderLabel(runtime, sender.address),
      sender: { name: sender.address, computer: runtime.readMachineName() },
      subject: mail.subject,
      body: mail.body
    })
    runtime.ensureOrchestrationPeerMailRelay(server.environmentId)
    return true
  } catch (error) {
    const code = error && typeof error === 'object' && 'code' in error ? String(error.code) : ''
    return /offline|disconnected|connection_closed|ECONNREFUSED|ENETUNREACH/i.test(code)
      ? 'offline'
      : 'unreachable'
  }
}

/** Wakes one member as ordinary orchestration mail: a bot by its id, anyone else at the session or
 *  terminal address it joined as. False, with nothing stored, when no one is there to read it. */
export async function deliverTopicWake(
  runtime: TopicWakeRuntime,
  event: TopicEventRecord,
  member: TopicMemberRecord,
  mail: TopicWakeMail
): Promise<boolean | 'offline' | 'unreachable'> {
  if (member.hostId !== 'local') {
    return sendRemoteWake(runtime, event, member, mail)
  }
  const sender = topicSender(event.topicId)
  if (member.participantKind === 'bot') {
    const to = recipient(member)
    const routed = await routeBotMail(
      { runtime, orchestrationCaller: undefined, recordMutationReceipt: undefined },
      {
        messageId: topicMessageId(event, member),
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
