import { useAppStore } from '@/store/index'
import { CONFIRMED_SHELL_MODE_RESET } from '../../../../../../shared/terminal/protocol/input-modes/terminal-mode-reset-profiles'
import type { ConnectPanePtySession } from '../connect-pane-pty-session'
import { isRemoteExecutionHostPtyId } from '../../../../../../shared/execution-host/remote-execution-host-pty-id'

/** Shell foreground and agent process lifetime are separate observations. */
export function settlePaneShellForeground(
  session: ConnectPanePtySession,
  reason: 'visible-pty' | 'command-finished' | 'process-exit'
): void {
  const state = useAppStore.getState()
  const ptyId = session.transport.getPtyId()
  session.clearStaleAgentTabTitleOnConfirmedShell()
  session.writeInputModeGround(CONFIRMED_SHELL_MODE_RESET)
  session.deps.onAgentExitedRef.current(session.pane.leafId)
  if (reason === 'process-exit') {
    session.visibleForegroundSamplePending = false
    session.visibleForegroundSampleSettled = false
  }
  if (reason === 'visible-pty' || reason === 'process-exit') {
    state.clearAgentLaunchConfig(session.cacheKey)
    if (ptyId && !isRemoteExecutionHostPtyId(ptyId)) {
      session.reconcileEndedProcessIfPaneQuiet(
        state.agentStatusByPaneKey.get(session.cacheKey)?.acceptedStatusSeq
      )
    }
  } else {
    session.settleDeferredCommandFinishedStatusDrop({ confirmedShell: true })
  }
}
