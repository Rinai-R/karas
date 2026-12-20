import { useEffect } from 'react'
import { safeFitAndThen } from '@/lib/pane-manager/terminal-fit/pane-fit'
import { getFitOverrideForPty } from '@/lib/pane-manager/terminal-fit/mobile-fit-overrides'
import { isPtyLocked } from '@/lib/pane-manager/mobile-driver-state'
import type { PaneManager } from '@/lib/pane-manager/pane-manager'
import type { PtyTransport } from '../pty-transport/pty-transport-types'

function scheduleTerminalFits(fit: () => void): () => void {
  const frame = requestAnimationFrame(fit)
  const timers = [50, 150, 400, 900].map((delay) => window.setTimeout(fit, delay))
  return () => {
    cancelAnimationFrame(frame)
    for (const timer of timers) {
      window.clearTimeout(timer)
    }
  }
}

export function useWebClientTerminalResize({
  isActive,
  isVisible,
  managerRef,
  terminalManager,
  paneTransportsRef
}: {
  isActive: boolean
  isVisible: boolean
  terminalManager: PaneManager | null
  managerRef: React.RefObject<PaneManager | null>
  paneTransportsRef: React.RefObject<Map<number, PtyTransport>>
}): void {
  useEffect(() => {
    if (!globalThis.__KARAS_WEB_CLIENT__ || !terminalManager || !isVisible || !isActive) {
      return
    }
    const fitAndForward = (): void => {
      const manager = managerRef.current
      if (manager !== terminalManager) {
        return
      }
      for (const pane of manager.getPanes()) {
        safeFitAndThen(pane, 'web-client-pty-resize', () => {
          const transport = paneTransportsRef.current.get(pane.id)
          if (!transport?.isConnected()) {
            return
          }
          const ptyId = transport.getPtyId()
          if (!ptyId || getFitOverrideForPty(ptyId) || isPtyLocked(ptyId)) {
            return
          }
          if (pane.terminal.cols < 8 || pane.terminal.rows < 4) {
            return
          }
          transport.resize(pane.terminal.cols, pane.terminal.rows)
        })
      }
    }
    return scheduleTerminalFits(fitAndForward)
  }, [terminalManager, isActive, isVisible, managerRef, paneTransportsRef])
}
