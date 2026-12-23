import type { LaunchResumeIdentityEvent } from './launch-resume-identity-event'
import { MAX_PANE_KEY_LEN } from '../../../shared/agent-hook-listener/listener-limits'
import { parsePaneKey } from '../../../shared/workspace-layout/stable-pane-id'
import { agentProviderSessionsEqual } from '../../../shared/agent-session/lifecycle/resume/agent-provider-session-equality'
import type { EnrichedAgentHookEventPayload } from './server-types'
import type { AgentHookEventPayload } from '../../../shared/agent-hook-listener/listener-event'
import { AgentHookServerModelWait } from './server-model-wait'

export abstract class AgentHookServerIngestLaunch extends AgentHookServerModelWait {
  /** Seed resume identity before the first hook; Codex SessionStart waits for the first turn (#10923). */
  recordLaunchResumeIdentity(event: LaunchResumeIdentityEvent): void {
    const paneKey = this.resolvePaneKeyAlias(event.paneKey.trim())
    const parsedPaneKey = parsePaneKey(paneKey)
    if (!parsedPaneKey || paneKey.length > MAX_PANE_KEY_LEN) {
      return
    }
    const worktreeId = this.filedHookWorkspace(paneKey, event.worktreeId?.trim() || undefined, null)
    if (worktreeId === null) {
      return
    }
    const previous = this.state.lastStatusByPaneKey.get(paneKey)
    this.forgetAgentExitBefore(paneKey, event.launchedAt)
    const sameConversation =
      previous?.payload.agentType === event.agentType &&
      agentProviderSessionsEqual(event.agentType, previous?.providerSession, event.providerSession)
    if (
      previous &&
      !previous.agentPresence?.ended &&
      (sameConversation ||
        (previous.providerSessionOnly !== true &&
          'receivedAt' in previous &&
          typeof previous.receivedAt === 'number' &&
          previous.receivedAt >= event.launchedAt))
    ) {
      return
    }
    const identity: AgentHookEventPayload &
      Pick<EnrichedAgentHookEventPayload, 'retainedForLiveness'> = {
      paneKey,
      tabId: parsedPaneKey.tabId,
      ...(worktreeId ? { worktreeId } : {}),
      connectionId: null,
      providerSession: event.providerSession,
      providerSessionOnly: true,
      // Hydration must retain this identity even if no first turn occurs before restart.
      retainedForLiveness: true,
      payload: { state: 'done', prompt: '', agentType: event.agentType }
    }
    this.applyNormalizedStatus(identity, undefined, 'launch')
  }
}
