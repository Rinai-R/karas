import {
  TOPIC_OWNER_PARTICIPANT_ID,
  type TopicMemberRecord,
  type TopicParticipantKind
} from '../../../../shared/topics/topic-schema'
import type { Bot } from '../../../../shared/bot-types'
import {
  LOCAL_EXECUTION_HOST_ID,
  type ExecutionHostId
} from '../../../../shared/execution-host/execution-host'
import { openBotHomeTab, openBotHomeTabById } from '@/lib/bot-catalog'
import { openOrchestrationDispatch } from '@/lib/agent-session/open/open-agent-message-sender'

/** Human-readable name for any Topic participant: bot name, role label, or "You", never raw UUIDs when a bot is known. */
export function resolveTopicParticipantName(
  participantId: string,
  participantKind: TopicParticipantKind,
  membersById: ReadonlyMap<string, TopicMemberRecord>,
  botsById: ReadonlyMap<string, Pick<Bot, 'name'>>
): string {
  if (participantKind === 'human' || participantId === TOPIC_OWNER_PARTICIPANT_ID) {
    return 'You'
  }
  const member = membersById.get(participantId)
  const trimmedRole = member?.roleLabel?.trim()
  if (trimmedRole) {
    return trimmedRole
  }
  if (participantKind === 'bot') {
    const bot = botsById.get(participantId)
    if (bot?.name.trim()) {
      return bot.name.trim()
    }
  }
  if (participantId.startsWith('karas_session_id:')) {
    return `Worker ${participantId.slice('karas_session_id:'.length, 'karas_session_id:'.length + 6)}`
  }
  if (participantId.startsWith('term_')) {
    return `Terminal ${participantId.slice('term_'.length, 'term_'.length + 6)}`
  }
  if (/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(participantId)) {
    return `${participantKind === 'bot' ? 'Bot' : 'Worker'} ${participantId.slice(0, 6)}`
  }
  return participantId
}

/** Single-letter monogram for a participant avatar. */
export function participantMonogram(name: string): string {
  const first = name.trim().charAt(0)
  return first ? first.toUpperCase() : '?'
}

/** Semantic token palette for participant avatars so light and dark themes stay consistent. */
const AVATAR_TONES = [
  'bg-agent-working/15 text-agent-working-text border-agent-working/30',
  'bg-status-success-background text-status-success border-status-success-border',
  'bg-status-warning-background text-status-warning-text border-status-warning-border',
  'bg-agent-question/15 text-agent-question-text border-agent-question/30'
] as const

export function participantAvatarTone(
  participantId: string,
  participantKind: TopicParticipantKind
): string {
  if (participantKind === 'bot') {
    return 'bg-ai-action-accent/18 text-ai-action-accent border-ai-action-accent/35'
  }
  if (participantKind === 'human') {
    return 'bg-secondary text-foreground border-border'
  }
  let hash = 0
  for (let i = 0; i < participantId.length; i += 1) {
    hash = (hash * 31 + participantId.charCodeAt(i)) | 0
  }
  return AVATAR_TONES[Math.abs(hash) % AVATAR_TONES.length]!
}

/** Topics live on this computer's local host, so only local bots list or create them in the sidebar. */
export function canHostLocalBotTopics(hostId: ExecutionHostId): boolean {
  return hostId === LOCAL_EXECUTION_HOST_ID
}

/** Opens the member's own session tab (bot home chat or local worker session/terminal). */
export async function openTopicMemberSession(
  member: TopicMemberRecord,
  displayName: string,
  botsById: ReadonlyMap<string, Bot>
): Promise<void> {
  if (member.participantKind === 'human' || member.hostId !== 'local') {
    return
  }
  if (member.participantKind === 'bot') {
    const bot = botsById.get(member.participantId)
    if (bot) {
      await openBotHomeTab(bot)
      return
    }
    await openBotHomeTabById({ hostId: LOCAL_EXECUTION_HOST_ID, id: member.participantId })
    return
  }
  await openOrchestrationDispatch(member.participantId, displayName, { kind: 'local' })
}
