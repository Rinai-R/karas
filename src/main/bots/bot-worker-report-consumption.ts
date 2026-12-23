import { getStructuredAgentSessionHost } from '../native-chat/agent-session-wire/host/structured-agent-session-registry'
import type { OrcaRuntimeService } from '../runtime/orca-runtime'
import type { BotHomeEvent } from './bot-home-inbox'
import { runtimeBotChats } from './bot-chat-session'
import { botOfSession } from './bot-session-tabs'

/** Carry the original mailbox and exact field ranges into the immutable Chat admission. */
export async function deliverWorkerHomeChat(
  runtime: OrcaRuntimeService,
  sessionId: string,
  event: BotHomeEvent,
  beforeDelivery: () => boolean
): Promise<number | null> {
  const { botId, messageId, operationId } = event
  const allowed = () => beforeDelivery() && botOfSession(runtime.bots, sessionId)?.id === botId
  if (event.source !== 'worker' || !allowed()) {
    return null
  }
  // The claim compared this exact serialized envelope to the source before releasing it.
  const mail: {
    runId: string
    dispatchId: string
    kind: string
    from: string
    subject: string
    body: string
    payload: string | null
  } = JSON.parse(event.body)
  let text = `Worker ${mail.dispatchId} (${mail.kind})`
  function append(value: string): readonly [number, number] {
    const start = text.length + 1
    text += `\n${value}`
    return [start, text.length]
  }
  const content = {
    subject: append(mail.subject || mail.kind),
    body: mail.body ? append(mail.body) : undefined,
    payload: mail.payload ? append(mail.payload) : undefined
  }
  const mailbox = `run:${mail.runId}`
  const expected = { runId: mail.runId, from: mail.from, text }
  const prior = await acceptedWorkerHomeChat(sessionId, operationId, messageId, expected)
  if (!allowed()) {
    return null
  }
  if (prior !== null) {
    return prior
  }
  await runtimeBotChats(runtime).sendToSession(
    botId,
    sessionId,
    text,
    { messageId: operationId, beforeDelivery: allowed },
    {
      kind: 'agent',
      senders: [],
      orchestration: {
        message: 'mail-notice',
        mailbox,
        dispatchId: null,
        messages: [{ messageId, runId: mail.runId, from: mail.from, content }]
      }
    }
  )
  const at = await acceptedWorkerHomeChat(sessionId, operationId, messageId, expected)
  return allowed() ? at : null
}

export async function acceptedWorkerHomeChat(
  sessionId: string,
  operationId: string,
  messageId: string,
  expected: { runId: string; from: string; text: string }
) {
  const host = getStructuredAgentSessionHost()
  if (!host) {
    return null
  }
  const at = await consumedWorkerReport(sessionId, operationId, messageId)
  if (at === null || host !== getStructuredAgentSessionHost()) {
    return null
  }
  const mailbox = `run:${expected.runId}`
  const result = await host.deps.journalDatabase.readers.point({
    sessionId,
    operation: {
      kind: 'mail-observation',
      attempt: {
        mailbox_handle: mailbox,
        message_id: messageId,
        session_id: sessionId,
        operation_id: operationId
      }
    }
  })
  if (result.kind !== 'mail-observation' || result.observation.state.kind !== 'accepted') {
    return null
  }
  const body = result.observation.body
  const block = body?.blocks[0]
  const notice = body?.from?.orchestration
  return host === getStructuredAgentSessionHost() &&
    block?.type === 'text' &&
    block.text === expected.text &&
    notice?.message === 'mail-notice' &&
    notice.mailbox === mailbox &&
    notice.messages.length === 1 &&
    notice.messages[0].messageId === messageId &&
    notice.messages[0].runId === expected.runId &&
    notice.messages[0].from === expected.from
    ? at
    : null
}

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
