import type { ConnectPanePtySession } from '../connect-pane-pty-session'
import type { PaneOwnerRetryOutcome } from '../../pty-transport/pty-transport-types'

export function isPaneOwnerRefusal(message: string): boolean {
  return (
    message.includes('terminal_pane_owner_changed') ||
    message.includes('terminal_pane_owner_unverified')
  )
}

/** `retry` resolves true once the pane reopened, false when it was held again. */
export function armPaneOwnerRetry(
  session: ConnectPanePtySession,
  generation: number,
  retry: () => Promise<boolean>
): void {
  if (session.runtimeEnvironmentId) {
    return
  }
  const retryPaneOwner = (): Promise<PaneOwnerRetryOutcome> | null => {
    if (
      session.disposed ||
      generation !== session.transportStreamGeneration ||
      session.deps.paneTransportsRef.current.get(session.pane.id) !== session.transport
    ) {
      return null
    }
    return retry()
  }
  session.transport.retryPaneOwner = retryPaneOwner
  session.transport.retryRecovery = () => retryPaneOwner() !== null
}
