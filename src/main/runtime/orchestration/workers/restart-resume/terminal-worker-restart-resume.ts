// A lost terminal worker waits for an explicit Resume. A replacement process reporting the
// same conversation can take over the Dispatch without starting a second agent.

import {
  claimLostWorkerRestart,
  claimWorkerRestartResume,
  isWorkerRestartOffered,
  openWorkerRestartStage,
  readReplacedWorkerRestartClaim,
  WORKER_RESTART_OFFERED_STAGE,
  WORKER_RESTART_RESUMED_STAGE
} from '../../db/worker-dispatch/worker-restart-resume'
import { RestartResumeHolds, type HeldWorker } from './restart-resume-holds'

export {
  RESTART_RESUME_REOPEN_WAIT_MS,
  type TerminalWorkerRestartResumeDeps
} from './restart-resume-holds'

/** How long a pane started again in place has to show its agent before the worker is reported lost. */
export const IN_PLACE_RESTART_RESUME_WAIT_MS = 120_000

export class TerminalWorkerRestartResume extends RestartResumeHolds {
  /** A held worker is resuming; nothing else reports it. */
  isHeld(dispatchId: string): boolean {
    return this.held.has(dispatchId)
  }

  /** Held, resumed by this start, or waiting on a person: the restart stop report has nothing to say. */
  isResumingThisStart(dispatchId: string): boolean {
    return this.held.has(dispatchId) || this.resumed.has(dispatchId) || this.isOffered(dispatchId)
  }

  holdInPlace(
    dispatchId: string,
    paneKey: string,
    lostIncarnation: string | null,
    fail: () => void,
    options: { replaced?: boolean } = {}
  ): boolean {
    if (this.held.has(dispatchId)) {
      return true
    }
    const replaced = options.replaced === true
    const offered = !replaced && this.isOffered(dispatchId)
    const db = this.deps.getDb()
    const claim = replaced
      ? readReplacedWorkerRestartClaim(db, dispatchId)
      : claimLostWorkerRestart(db, dispatchId, WORKER_RESTART_OFFERED_STAGE)
    if (!claim) {
      return false
    }
    const worker: HeldWorker = {
      claim,
      fail,
      ...(replaced ? { replaced: true } : { offered: true })
    }
    this.held.set(dispatchId, worker)
    if (!replaced && !offered) {
      this.deps.offersChanged()
    }
    worker.inPlace = { paneKey, lostIncarnation, timer: this.inPlaceExpiry(dispatchId, worker) }
    this.indexInPlaceHold(dispatchId, worker)
    // Its agent may have reported before this hold began.
    this.recheckHeldPane(paneKey)
    return true
  }

  /** A person chose Resume on an offered worker. True once its agent owns the Dispatch. */
  async resumeOffered(dispatchId: string, fail: () => void): Promise<boolean> {
    const db = this.deps.getDb()
    const pending = this.held.get(dispatchId)
    // Already resuming from another Resume: that one decides.
    if (!db || (pending && !pending.offered)) {
      return pending?.answer ?? pending !== undefined
    }
    const stage = openWorkerRestartStage(db, dispatchId)
    // Resumed already from another client: that resume stands.
    const claim = stage === WORKER_RESTART_OFFERED_STAGE && claimWorkerRestartResume(db, dispatchId)
    if (!claim) {
      return stage === WORKER_RESTART_RESUMED_STAGE
    }
    if (pending) {
      // Its pane has not shown the agent yet: the answer waits until it does, or it is reported lost.
      delete pending.offered
      pending.answer = new Promise((resolve) => (pending.settled = resolve))
      return pending.answer
    }
    const worker: HeldWorker = { claim, fail }
    this.held.set(dispatchId, worker)
    const dispatch = db.getDispatchContextById(dispatchId)
    const paneKey = dispatch?.assignee_pane_key ?? ''
    const handle = paneKey ? this.deps.handleForPane(paneKey) : null
    const live = handle ? this.deps.terminalAuthority(handle)?.processIncarnation : undefined
    const bound = live !== undefined && live === dispatch?.process_incarnation
    // Its pane runs its own conversation, bound or restored late: never a second copy, nor another's.
    const inPane = this.deps.paneConversation(paneKey, claim.session.providerSession.id)
    const own = inPane === 'own' || (bound && inPane === 'unknown')
    // A repeat Resume while this one runs shares its answer.
    worker.answer =
      handle && live !== undefined && own
        ? this.bind(dispatchId, worker, handle, { rebind: !bound }).catch(() => {
            this.giveUp(dispatchId)
            return false
          })
        : this.reopen(dispatchId, worker)
    return worker.answer
  }

  /** A pane's process changed: an agent that reported its conversation before then is bound now,
   *  since its hooks report a conversation only when it changes. */
  recheckHeldPanes(): void {
    // Runs on every PTY registration and graph sync; nearly always nothing waits.
    if (this.heldByPaneKey.size === 0) {
      return
    }
    for (const paneKey of this.heldByPaneKey.keys()) {
      this.recheckHeldPane(paneKey)
    }
  }

  private recheckHeldPane(paneKey: string): void {
    if (!this.heldByPaneKey.has(paneKey)) {
      return
    }
    this.observePaneAgents(
      this.deps.paneSessions(paneKey).map((sessionId) => ({ paneKey, sessionId }))
    )
  }

  /** Panes whose agent reported its conversation; a held pane's new process takes its Dispatch. */
  observePaneAgents(sessions: readonly { paneKey: string; sessionId: string }[]): void {
    // Runs on every hook status change; nearly always nothing waits.
    if (this.heldByPaneKey.size === 0 || sessions.length === 0) {
      return
    }
    for (const { paneKey, sessionId } of sessions) {
      const dispatchIds = this.heldByPaneKey.get(paneKey)
      if (!dispatchIds) {
        continue
      }
      for (const dispatchId of dispatchIds) {
        const worker = this.held.get(dispatchId)
        const inPlace = worker?.inPlace
        // Only the worker's own conversation in its own pane takes the Dispatch, not another agent there.
        if (!worker || !inPlace || worker.claim.session.providerSession.id !== sessionId) {
          continue
        }
        const handle = this.deps.handleForPane(inPlace.paneKey)
        const authority = handle ? this.deps.terminalAuthority(handle) : null
        if (!handle || !authority || authority.processIncarnation === inPlace.lostIncarnation) {
          continue
        }
        inPlace.timer.cancel()
        void this.bind(dispatchId, worker, handle).catch(() => this.giveUp(dispatchId))
      }
    }
  }

  /** A pane started again in place has a while to show its agent. An offer outlives a pane that
   *  never shows it: Resume then reopens it in a new terminal. */
  private inPlaceExpiry(dispatchId: string, worker: HeldWorker): { cancel: () => void } {
    const expire = () => (worker.offered ? this.removeHeld(dispatchId) : this.giveUp(dispatchId))
    return this.deps.setTimer(expire, IN_PLACE_RESTART_RESUME_WAIT_MS)
  }

  private isOffered(dispatchId: string): boolean {
    const db = this.deps.getDb()
    return db !== null && isWorkerRestartOffered(db, dispatchId)
  }

  /** Record an offer without launching a terminal or submitting a prompt. */
  offer(dispatchId: string): boolean {
    if (this.held.has(dispatchId) || this.isOffered(dispatchId)) {
      return true
    }
    const claim = claimLostWorkerRestart(
      this.deps.getDb(),
      dispatchId,
      WORKER_RESTART_OFFERED_STAGE
    )
    if (claim) {
      this.deps.offersChanged()
    }
    return claim !== null
  }
}
