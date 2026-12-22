import type { AgentHookEventPayload } from '../../../shared/agent-hook-listener/listener-event'

/** What the agent in a pane should be told ahead of its next tool call, and how to mark it told. */
export type AgentHookTopicContext = {
  /** A note due now for the pane's agent; null when nothing changed. */
  note: (paneKey: string) => Promise<{ text: string; commit: () => void } | null>
  /** The pane's person submitted a prompt. */
  personSpoke: (paneKey: string) => void
  /** The pane's agent compacted its context. */
  compacted: (paneKey: string) => void
}

let topicContext: AgentHookTopicContext | null = null

/** The runtime names who a pane's agent is in its Topics; the hook server only reads it. */
export function setAgentHookTopicContext(context: AgentHookTopicContext | null): void {
  topicContext = context
}

/** Counts a person's prompt and a compaction; never fails a hook. */
export function observeAgentHookTopicEvent(
  owner: Pick<AgentHookEventPayload, 'paneKey' | 'hookEventName'>
): void {
  if (!topicContext || !owner.paneKey) {
    return
  }
  try {
    if (owner.hookEventName === 'UserPromptSubmit') {
      topicContext.personSpoke(owner.paneKey)
    } else if (owner.hookEventName === 'PostCompact') {
      topicContext.compacted(owner.paneKey)
    }
  } catch {
    // A Topic read that fails leaves the hook as it was.
  }
}

/** A note due for the pane's agent ahead of this tool call. */
export async function agentHookTopicNote(
  paneKey: string | undefined
): Promise<{ text: string; commit: () => void } | null> {
  if (!topicContext || !paneKey) {
    return null
  }
  try {
    return await topicContext.note(paneKey)
  } catch {
    return null
  }
}
