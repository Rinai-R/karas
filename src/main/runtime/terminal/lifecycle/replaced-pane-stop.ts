import { RuntimePtyExitWorkerObservation } from './pty-exit-worker-observation'
import { stopReplacedTerminals } from '../recovery/layout-command-pane-starts'

/** Main's stop of a terminal it replaces in its pane, and the start that replaces it. */
export abstract class RuntimeReplacedPaneStop extends RuntimePtyExitWorkerObservation {
  /** Stops the terminals a layout command replaces before its write; false keeps their bindings. */
  protected stopLayoutCommandTerminals(ptyIds: readonly string[]): boolean {
    return stopReplacedTerminals(ptyIds, (ptyId) => {
      this.forgetRestoredPaneStart(ptyId)
      const incarnationId = this.ptysById.get(ptyId)?.incarnationId ?? null
      const settleStop = this.intentionalPtyStops.mark(ptyId, 'replaced', incarnationId)
      const killed = this.ptyController?.kill(ptyId) ?? false
      settleStop(killed)
      return killed
    })
  }
}
