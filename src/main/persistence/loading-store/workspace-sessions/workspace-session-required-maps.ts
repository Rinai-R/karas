import type { WorkspaceSessionState } from '../../../../shared/workspace-session/workspace-session-state-types'

export type LegacyAgentSessionFields = {
  sleepingAgents?: unknown
  sleepingAgentSessionsByPaneKey?: unknown
}

export function hasLegacyAgentSessions(value: unknown): boolean {
  return (
    value !== null &&
    typeof value === 'object' &&
    (Object.hasOwn(value, 'sleepingAgents') ||
      Object.hasOwn(value, 'sleepingAgentSessionsByPaneKey'))
  )
}

/** Older windows and paired hosts can submit pre-upgrade snapshots after profile migration. */
export function withoutLegacyAgentSessions(
  session: WorkspaceSessionState & LegacyAgentSessionFields
): WorkspaceSessionState {
  if (!hasLegacyAgentSessions(session)) {
    return session
  }
  const { sleepingAgents: _legacy, sleepingAgentSessionsByPaneKey: _retired, ...current } = session
  return current
}

/** Restore required maps omitted by the renderer's sparse host split. */
export function withRequiredWorkspaceSessionMaps(
  session: WorkspaceSessionState
): WorkspaceSessionState {
  return {
    ...session,
    tabsByWorktree: session.tabsByWorktree ?? {},
    terminalLayoutsByTabId: session.terminalLayoutsByTabId ?? {}
  }
}
