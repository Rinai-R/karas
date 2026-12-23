import { releaseDeferredCwdFence } from './deferred-spawn-release'
import type { SpawnDeferralReason } from '../../../../../../shared/terminal/pty/admission/spawn-admission-contract'
import {
  clearPaneSpawnDeferral,
  getPaneSpawnDeferral,
  setPaneSpawnDeferral
} from '@/components/terminal-pane/session-restore/spawn-deferral/pane-spawn-deferral-registry'
import {
  cancelDeferredRestoreRetry,
  queueDeferredRestoreRetry
} from '@/components/terminal-pane/session-restore/spawn-deferral/pane-spawn-deferral-drain'
import {
  canResumeHostAutomaticRestores,
  resumeHostAutomaticRestores
} from '@/runtime/hosts/connections/resume-host-automatic-restores'
import type { ConnectPanePtySession } from '../connect-pane-pty-session'
import { startPaneThroughMainThenAttach } from './main-pane-start-request'
import type { FreshSpawnOptions } from '../startup/fresh-spawn-types'

type DeferredSpawn = {
  reason: SpawnDeferralReason
  options: FreshSpawnOptions
  /** Preserves dead-session reattach identity and WSL restore args across deferral retries. */
  retry?: () => Promise<string | null>
}

/** Adds "Resume automatic restores" once the pane's host proves it can clear the pause. */
function offerHostResume(
  session: ConnectPanePtySession,
  deferral: { reason: SpawnDeferralReason; resume: () => void }
): void {
  const environmentId: string | null = session.runtimeEnvironmentId ?? null
  void canResumeHostAutomaticRestores(environmentId).then((supported) => {
    if (!supported || getPaneSpawnDeferral(session.cacheKey)?.resume !== deferral.resume) {
      return
    }
    setPaneSpawnDeferral(session.cacheKey, {
      ...deferral,
      resumeAutomaticRestores: () => {
        void resumeHostAutomaticRestores(environmentId)
          .catch((error: unknown) => {
            console.warn('[terminal] could not resume automatic restores', error)
          })
          // Why either way: the user asked for this pane, which resumes as their own even if paused.
          .finally(() => deferral.resume())
      }
    })
  })
}

/** A restore the host kept asleep: the pane shows a sleeping overlay and retries when opened. */
export function installSpawnDeferredSleep(session: ConnectPanePtySession): void {
  // Set by the transport for the spawn in flight; read when that spawn settles without a PTY.
  session.pendingSpawnDeferral = null
  session.deferredSpawn = null

  session.enterSpawnDeferredSleep = (
    reason: SpawnDeferralReason,
    options: FreshSpawnOptions,
    requestedUserResume: boolean,
    retry?: () => Promise<string | null>
  ): void => {
    releaseDeferredCwdFence(session)
    session.deferredSpawn = { reason, options, ...(retry ? { retry } : {}) }
    const deferral = { reason, resume: () => void session.resumeDeferredSpawn() }
    setPaneSpawnDeferral(session.cacheKey, deferral)
    if (reason === 'paused') {
      // Why no background retry: a crash pause is cleared by the user, not by waiting.
      offerHostResume(session, deferral)
    } else {
      queueDeferredRestoreRetry(
        session.cacheKey,
        session.runtimeEnvironmentId ?? null,
        async () => (await session.resumeDeferredSpawn().catch(() => null)) !== null
      )
    }
    session.settlePaneAttachAttempt?.('failed')
    if (!requestedUserResume) {
      // Why: a pane opened (on desktop or mobile) while its automatic restore was in flight retries as user-resume.
      queueMicrotask(() => session.resumeDeferredSpawnOnReveal())
    }
  }

  session.resumeDeferredSpawn = (): Promise<string | null> => {
    const deferred: DeferredSpawn | null = session.deferredSpawn
    if (!deferred || session.disposed || session.transport.getPtyId()) {
      return Promise.resolve(null)
    }
    session.deferredSpawn = null
    cancelDeferredRestoreRetry(session.cacheKey)
    const resuming = { reason: deferred.reason, resume: () => {}, resuming: true as const }
    setPaneSpawnDeferral(session.cacheKey, resuming)
    const settle = (): void => {
      if (getPaneSpawnDeferral(session.cacheKey) === resuming) {
        clearPaneSpawnDeferral(session.cacheKey)
      }
    }
    const spawned: Promise<string | null> = deferred.retry
      ? deferred.retry()
      : startPaneThroughMainThenAttach(session, () => session.startFreshSpawn(deferred.options))
    return spawned.finally(settle)
  }

  session.resumeDeferredSpawnOnReveal = (): void => {
    if (session.deferredSpawn && session.deps.isVisibleRef.current) {
      void session.resumeDeferredSpawn()
    }
  }

  session.disposeSpawnDeferral = (): void => {
    session.deferredSpawn = null
    cancelDeferredRestoreRetry(session.cacheKey)
    clearPaneSpawnDeferral(session.cacheKey)
  }
}
