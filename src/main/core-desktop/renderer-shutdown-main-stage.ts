import type { ExecutionHostId } from '../../shared/execution-host/execution-host'
import { structuralValuesEqual } from '../../shared/collections/structural-value-equality'
import type { WindowViewRecord } from '../../shared/workspace-layout/persistence/window-view-record'
import type { WorkspaceSessionState } from '../../shared/workspace-session/workspace-session-state-types'
import type { Store } from '../persistence/loading-store/store'
import type { WrittenWorkspaceScope } from '../persistence/loading-store/workspace-sessions/workspace-session-write-listeners'
import {
  windowViewSaveForMainWithTouched,
  type ReconnectFactsFor
} from '../persistence/window-save-view'
import { windowWrittenWorkspacesForFullSave } from '../persistence/window-session-written-workspaces'

function isUnchangedFullSession(
  stored: WorkspaceSessionState,
  next: WorkspaceSessionState
): boolean {
  const storedFields: Readonly<Record<string, unknown>> = stored
  const nextFields: Readonly<Record<string, unknown>> = next
  for (const key of new Set([...Object.keys(storedFields), ...Object.keys(nextFields)])) {
    const prevValue = storedFields[key]
    const nextValue = nextFields[key]
    if (prevValue === nextValue) {
      continue
    }
    if (
      prevValue === undefined ||
      nextValue === undefined ||
      !structuralValuesEqual(prevValue, nextValue)
    ) {
      return false
    }
  }
  return true
}

/** Keep main's layout and write the window's view record, including scrollback. */
export function stagedSessionForMain(
  store: Pick<Store, 'getWorkspaceSession'>,
  state: WorkspaceSessionState,
  hostId: ExecutionHostId | undefined,
  view: WindowViewRecord | undefined,
  reconnectFactsFor: ReconnectFactsFor | undefined
): { session: WorkspaceSessionState; written?: WrittenWorkspaceScope; unchanged: boolean } {
  const session = store.getWorkspaceSession(hostId)
  const { session: nextSession, touched } = windowViewSaveForMainWithTouched(
    session,
    state,
    hostId,
    view,
    reconnectFactsFor,
    store
  )
  const unchanged =
    touched !== null && touched.size === 0 && isUnchangedFullSession(session, nextSession)
  if (unchanged) {
    return { session, written: { workspaces: new Set() }, unchanged: true }
  }
  const saveWritten = touched
    ? windowWrittenWorkspacesForFullSave(session, nextSession, touched)
    : undefined
  return { session: nextSession, written: saveWritten, unchanged: false }
}
