import type { TerminalLaunchResult } from '../../../../../../shared/agent-session/lifecycle/agent-session-resume'
import { useAppStore } from '@/store/index'
import { announceAntigravityTerminalAccountFallback } from '@/lib/provider-accounts/antigravity-account-switch-toasts'
import type { ConnectPanePtySession } from '../connect-pane-pty-session'
import type { ReattachPayloadSession } from '../reattach/reattach-payload-session'

export function captureTerminalLaunchContext(
  session: ConnectPanePtySession | ReattachPayloadSession
) {
  const state = useAppStore.getState()
  return {
    registration: state.agentLaunchConfigByPaneKey[session.cacheKey],
    status: state.agentStatusByPaneKey.get(session.cacheKey),
    paneStartup: session.paneStartup
  }
}

export type TerminalLaunchContext = ReturnType<typeof captureTerminalLaunchContext>

export function applyTerminalLaunchResult(
  session: ConnectPanePtySession | ReattachPayloadSession,
  result: TerminalLaunchResult & { isReattach?: boolean },
  context: TerminalLaunchContext,
  kind: 'creator' | 'observer'
): void {
  const state = useAppStore.getState()
  const currentStartup = session.paneStartup
  const currentRegistration = state.agentLaunchConfigByPaneKey[session.cacheKey]
  const superseded =
    (currentStartup && currentStartup !== context.paneStartup) ||
    (currentRegistration && currentRegistration !== context.registration) ||
    (state.agentStatusByPaneKey.get(session.cacheKey) &&
      state.agentStatusByPaneKey.get(session.cacheKey) !== context.status)
  if (superseded) {
    return
  }
  session.registerEffectiveLaunchConfig(result.launchConfig, {
    launchToken: result.launchToken,
    launchAgent: result.launchAgent
  })
  if (result.antigravityAccountNotice && !result.isReattach && kind === 'creator') {
    announceAntigravityTerminalAccountFallback(result.antigravityAccountNotice)
  }
}
