import {
  recoveryDiagnostics,
  type RemoteDiagnostics
} from '../../../../src/shared/remote-runtime/remote-link/diagnostics'
import type { ConnectionLogSink } from '../../diagnostics/connection/connection-log-types'
import { remoteConnectionPath, type RemoteConnectionPath } from './path'

export function mobileRemoteDiagnostics(onLog: ConnectionLogSink): RemoteDiagnostics {
  let path: RemoteConnectionPath = 'remote'
  let sequence = 0
  return recoveryDiagnostics((entry) => {
    if (entry.event === 'link' && entry.state === 'connected') {
      path = remoteConnectionPath(entry.path)
    }
    const reason = 'reason' in entry ? entry.reason : undefined
    const state = 'state' in entry ? entry.state : undefined
    const warning =
      (reason && reason !== 'local-close' && reason !== 'app-background') ||
      state?.endsWith('failed') ||
      state === 'expired' ||
      state === 'disconnected' ||
      (entry.event === 'heartbeat' && entry.missed > 0)
    const ts = Date.now()
    onLog({
      id: `remote-${ts}-${++sequence}`,
      ts,
      level: warning ? 'warn' : 'info',
      path,
      message: ['remote.' + entry.event, state, reason].filter(Boolean).join(' '),
      detail: Object.entries(entry)
        .filter(
          ([key, value]) =>
            value !== undefined && key !== 'event' && key !== 'state' && key !== 'reason'
        )
        .map(([key, value]) => `${key}=${value}`)
        .join(' ')
    })
    if (entry.event === 'link' && state === 'closed') {
      path = 'remote'
    }
  })
}
