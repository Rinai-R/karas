import { paneHoldsSession } from '../../terminal/surface/main-terminal-surfaces'
import { OrcaRuntimeWithApplyMobileSessionTabNavigation } from './apply-mobile-session-tab-navigation'
import { agentProviderSessionsEqual } from '../../../../shared/agent-session/lifecycle/resume/agent-provider-session-equality'
import type { OrcaRuntimeWithResolveMobileSessionTerminalCommand as MobileTerminalStartup } from '../../terminal/launch/mobile-terminal-startup'
import type { OrcaRuntimeWithMarkPtyLivenessUnverifiable as PtyExitFloor } from '../../terminal/layout/terminal-input-floor'
import type { OrcaRuntimeWithStopTerminalsForWorktree as SessionEditHost } from '../../terminal/stop/worktree-terminal-stop'
import {
  AgentSessionResumeClaims,
  type AgentSessionResumeHold,
  type ResumedAgentSession
} from './agent-session-resume-claims'

export abstract class OrcaRuntimeWithAgentSessionResumeOwnership extends OrcaRuntimeWithApplyMobileSessionTabNavigation {
  protected abstract resolveMobileSessionResumeCommand(
    ...args: Parameters<MobileTerminalStartup['resolveMobileSessionResumeCommand']>
  ): ReturnType<MobileTerminalStartup['resolveMobileSessionResumeCommand']>
  protected abstract commitWorkspaceSessionEdit(
    ...args: Parameters<SessionEditHost['commitWorkspaceSessionEdit']>
  ): ReturnType<SessionEditHost['commitWorkspaceSessionEdit']>
  abstract subscribeToPtyExit(
    ...args: Parameters<PtyExitFloor['subscribeToPtyExit']>
  ): ReturnType<PtyExitFloor['subscribeToPtyExit']>

  protected readonly agentSessionResumeClaims = new AgentSessionResumeClaims({
    reported: (hold) => this.hookStoreReportsResumeHold(hold),
    watchExit: (ptyId, onExit) => this.subscribeToPtyExit(ptyId, onExit),
    watchReports: (onChange) =>
      this.subscribeAgentProviderSessionChangesFn?.(onChange) ?? (() => {})
  })

  /** The hook store names the held session in its pane, from a row since the claim. */
  private hookStoreReportsResumeHold(hold: AgentSessionResumeHold): boolean {
    // Why since the claim: the pane's earlier agent may have named the same session.
    return (this.getAgentProviderSessionRowsForPaneFn?.(hold.paneKey) ?? []).some(
      (row) =>
        row.paneKey === hold.paneKey &&
        agentProviderSessionsEqual(hold.agent, row.providerSession, hold.providerSession) &&
        (row.evidenceObservedAt ?? row.receivedAt) >= hold.claimedAt
    )
  }

  /** The host's hook store places this conversation in a pane other than `ownPaneKey`, not proven exited. */
  protected async isProviderSessionLiveInAnotherPane(
    session: ResumedAgentSession,
    ownPaneKey: string
  ): Promise<boolean> {
    const otherPaneKeys = new Set(
      this.getAgentRowsForProviderSession(session.agent, session.providerSession)
        .filter(
          (row) =>
            row.paneKey !== ownPaneKey &&
            agentProviderSessionsEqual(session.agent, row.providerSession, session.providerSession)
        )
        .map((row) => row.paneKey)
    )
    if (otherPaneKeys.size === 0) {
      return false
    }
    // Index matching PTYs in a single pass with a cached pane reader rather than scanning per holder pane.
    const paneOfPty = this.captureTerminalPaneReader()
    const panePtyIdsByPaneKey = new Map<string, string[]>()
    for (const pty of this.ptysById.values()) {
      const ptyPaneKey = paneOfPty(pty).paneKey
      if (ptyPaneKey !== null && otherPaneKeys.has(ptyPaneKey)) {
        let ids = panePtyIdsByPaneKey.get(ptyPaneKey)
        if (!ids) {
          ids = []
          panePtyIdsByPaneKey.set(ptyPaneKey, ids)
        }
        ids.push(pty.ptyId)
      }
    }
    // Only proven exit releases holders; dropped relays or unhydrated PTYs may still write the transcript.
    const holderPaneKeys = [...otherPaneKeys].filter((paneKey) =>
      paneHoldsSession(this, paneKey, panePtyIdsByPaneKey.get(paneKey) ?? [], (ptyId) =>
        this.isPtyKnownExited(ptyId)
      )
    )
    if (holderPaneKeys.length === 0) {
      return false
    }
    // Agents can exit while shells live; proven hook exit releases the hold.
    const verdicts = await Promise.all(
      holderPaneKeys.map((paneKey) =>
        this.checkHookAgentPresenceFn
          ? this.checkHookAgentPresenceFn(paneKey, 0).catch(() => null)
          : Promise.resolve(null)
      )
    )
    return verdicts.some((verdict) => verdict !== 'exited')
  }
}
