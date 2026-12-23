/** Tracks PTY changes for incremental graph installation and terminal surfaces. */
export class TerminalHandleTouches {
  private readonly ptyListeners = new Set<(ptyId: string | null) => void>()
  private readonly installPtyListeners = new Set<(ptyId: string | null) => void>()

  listenPty(listener: (ptyId: string | null) => void): () => void {
    this.ptyListeners.add(listener)
    return () => void this.ptyListeners.delete(listener)
  }

  /** Subscribes to install-only PTY record updates (e.g. OSC title or tail wait-state) without recomposing. */
  listenInstallPty(listener: (ptyId: string | null) => void): () => void {
    this.installPtyListeners.add(listener)
    return () => void this.installPtyListeners.delete(listener)
  }

  /** Marks a PTY dirty for incremental window-graph install without triggering surface recomposition. */
  touchInstallPty(ptyId: string | null | undefined): void {
    if (ptyId === undefined || this.installPtyListeners.size === 0) {
      return
    }
    for (const listener of this.installPtyListeners) {
      try {
        listener(ptyId)
      } catch {
        /* Bookkeeping must not refuse a terminal action. */
      }
    }
  }

  /** Names a PTY whose liveness or handle binding changed (null: any PTY). */
  touchPty(ptyId: string | null | undefined): void {
    if (ptyId === undefined || this.ptyListeners.size === 0) {
      return
    }
    for (const listener of this.ptyListeners) {
      try {
        listener(ptyId)
      } catch {
        /* Bookkeeping must not refuse a terminal action. */
      }
    }
  }

  touchHandlePtys(
    previousPtyId: string | null | undefined,
    nextPtyId: string | null | undefined
  ): void {
    if (previousPtyId) {
      this.touchPty(previousPtyId)
    }
    if (nextPtyId && nextPtyId !== previousPtyId) {
      this.touchPty(nextPtyId)
    }
  }
}
