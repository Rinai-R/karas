import type {
  StructuredAgentSessionTurnContext,
  StructuredAgentSessionTurnContextPlan
} from '../native-chat/agent-session-wire/structured-agent-session-turn-context'
import type { TopicStatusbar } from './topic-statusbar'

type Plan = StructuredAgentSessionTurnContextPlan | null

/** `plan` and `launchUpdate` with the Topic status note added, composed over the host's own. */
function withNote(own: Plan, note: { text: string; commit: () => void } | null): Plan {
  if (!note) {
    return own
  }
  if (!own) {
    return { text: note.text, given: () => note.commit() }
  }
  return {
    ...own,
    text: own.text ? `${own.text}\n\n${note.text}` : note.text,
    given: (receipt) => {
      own.given(receipt)
      note.commit()
    }
  }
}

/**
 * The host's turn context with each agent's Topic status note riding on the turns it opens. A
 * person's message starts a new turn for the note's pacing; mail and reports carry it only when
 * something changed that it must not wait for.
 */
export function withTopicStatusbar(
  own: StructuredAgentSessionTurnContext | undefined,
  statusbar: TopicStatusbar,
  participantOf: (sessionId: string) => string | null
): StructuredAgentSessionTurnContext {
  const noteFor = (sessionId: string) => {
    const participant = participantOf(sessionId)
    return participant ? statusbar.note(participant) : null
  }
  return {
    ...own,
    plan: async (sessionId, message, held, clientMessageId) =>
      withNote(
        (await own?.plan(sessionId, message, held, clientMessageId)) ?? null,
        await noteFor(sessionId)
      ),
    launchUpdate: async (sessionId, message, held) =>
      withNote(
        (await own?.launchUpdate?.(sessionId, message, held)) ?? null,
        await noteFor(sessionId)
      ),
    handedOver: (sessionId, message) => {
      own?.handedOver?.(sessionId, message)
      // Only a person's words start a turn of theirs; mail and reports do not.
      if (message.role === 'user' && message.from === undefined) {
        const participant = participantOf(sessionId)
        if (participant) {
          statusbar.personSpoke(participant)
        }
      }
    }
  }
}
