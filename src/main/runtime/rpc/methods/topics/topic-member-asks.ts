import type { TopicMemberAsk, TopicMemberRecord } from '../../../../../shared/topics/topic-schema'
import {
  TERMINAL_PERMISSION_REASONS,
  waitingFromPrompt
} from '../../../../automations/observation/automation-run-waiting'
import { getStructuredAgentSessionHost } from '../../../../native-chat/agent-session-wire/host/structured-agent-session-registry'
import { resolveOrchestrationParty } from '../../../orchestration/addressing/orchestration-party'
import { readAgentSessionRecordStore } from '../../../orchestration/addressing/session-lineage/structured-session-lineage'
import { lookupOrcaAgentSession } from '../../../orchestration/mailbox/routing/structured-session-mail-address'
import type { OrcaRuntimeService } from '../../../orca-runtime'

export type TopicAskRuntime = Pick<
  OrcaRuntimeService,
  'getOrchestrationDb' | 'getTerminalInteractiveWait' | 'bots'
>

const CHAT_WORK_READ_MS = 1_500

/** The chat a member runs in on this host: a bot's own chat, or a worker's session. */
function chatSessionOf(runtime: TopicAskRuntime, member: TopicMemberRecord): string | null {
  if (member.participantKind === 'bot') {
    return runtime.bots.list().find((bot) => bot.id === member.participantId)?.chatSessionId ?? null
  }
  const party = resolveOrchestrationParty(member.participantId, runtime.getOrchestrationDb())
  if (party.orcaSessionId === null) {
    return null
  }
  const store = readAgentSessionRecordStore()
  const found = store ? lookupOrcaAgentSession(store, party.orcaSessionId) : null
  return found?.kind === 'found' ? found.record.sessionId : null
}

async function askOf(
  runtime: TopicAskRuntime,
  member: TopicMemberRecord
): Promise<TopicMemberAsk | null> {
  const sessionId = chatSessionOf(runtime, member)
  if (sessionId) {
    const host = getStructuredAgentSessionHost()
    const signal = AbortSignal.timeout(CHAT_WORK_READ_MS)
    const work = host ? await host.currentWork(sessionId, { signal }) : null
    const prompts = work?.actionablePrompts() ?? []
    const prompt = prompts.find((item) => item.body.kind === 'approval') ?? prompts[0]
    const waiting = prompt ? waitingFromPrompt(prompt) : undefined
    return waiting && (waiting.on === 'permission' || waiting.on === 'question')
      ? { participantId: member.participantId, kind: waiting.on, title: waiting.what ?? '' }
      : null
  }
  const party = resolveOrchestrationParty(member.participantId, runtime.getOrchestrationDb())
  if (party.terminalHandle === null) {
    return null
  }
  const wait = await runtime.getTerminalInteractiveWait(party.terminalHandle)
  if (!wait) {
    return null
  }
  const permission = !wait.reason || TERMINAL_PERMISSION_REASONS.has(wait.reason)
  return {
    participantId: member.participantId,
    kind: permission ? 'permission' : 'question',
    title: wait.reason ?? ''
  }
}

/** Members on this host waiting on the person now; a member whose state cannot be read is left out. */
export async function topicMemberAsks(
  runtime: TopicAskRuntime,
  members: readonly TopicMemberRecord[]
): Promise<TopicMemberAsk[]> {
  const asks = await Promise.all(
    members
      .filter((member) => member.hostId === 'local' && member.participantKind !== 'human')
      .map((member) => askOf(runtime, member).catch(() => null))
  )
  return asks.filter((ask): ask is TopicMemberAsk => ask !== null)
}
