import { isRemoteRuntimePtyId } from '../../../../../../shared/remote-runtime/remote-runtime-pty-id'
import type { ConnectPanePtySession } from '../connect-pane-pty-session'

/** A missing PTY may cold-start here. Never forward the pane’s original startup request. */
export function buildDeferredReattachConnectFields(args: {
  session: ConnectPanePtySession
  wslArgs: { wslPassiveRestore?: true }
  attachOnlyView: boolean
  afterMainStart: boolean
}) {
  const { session, wslArgs, attachOnlyView, afterMainStart } = args
  return {
    replacementShellEnv: session.paneIdentityEnv,
    ...(session.shouldDeclareHiddenAtSpawn() ? { initiallyHidden: true } : {}),
    ...(attachOnlyView ? { attachOnlyView: true as const } : {}),
    ...(afterMainStart ? { verifyPreHandlerExitIncarnation: true as const } : {}),
    ...wslArgs
  }
}

/** Tracks the pending pane serializer declaration across one deferred reattach attempt. */
export function declareReattachPendingSerializer(
  session: ConnectPanePtySession,
  deferredReattachSessionId: string
): {
  abandon: (generation: number) => Promise<void>
  settle: (accepted: boolean, result: unknown) => Promise<void>
} {
  // Declare before connect; Electron's ordered IPC suppresses daemon seeding before reattach (docs/mobile-prefer-renderer-scrollback.md, prerequisite #4).
  const preSignalPromise =
    session.runtimeEnvironmentId || isRemoteRuntimePtyId(deferredReattachSessionId)
      ? Promise.resolve(null)
      : window.api.pty.declarePendingPaneSerializer(session.cacheKey).catch(() => null)

  return {
    async abandon(generation: number): Promise<void> {
      session.finishReattachLiveDataDeferral(false, generation)
      const gen = await preSignalPromise
      if (typeof gen === 'number') {
        void window.api.pty.clearPendingPaneSerializer(session.cacheKey, gen).catch(() => {})
      }
    },
    async settle(accepted: boolean, result: unknown): Promise<void> {
      const gen = await preSignalPromise
      if (typeof gen !== 'number') {
        return
      }
      if (!accepted) {
        await window.api.pty.clearPendingPaneSerializer(session.cacheKey, gen).catch(() => {})
        return
      }
      const settledPtyId =
        result && typeof result === 'object' && 'id' in result && typeof result.id === 'string'
          ? result.id
          : (session.transport.getPtyId() ?? deferredReattachSessionId)
      const hasRestorePayload =
        result &&
        typeof result === 'object' &&
        ('snapshot' in result || 'replay' in result || 'coldRestore' in result)
      await (hasRestorePayload
        ? session.settlePaneSerializerAfterReplay(settledPtyId, gen)
        : window.api.pty.settlePaneSerializer(session.cacheKey, gen))
    }
  }
}
