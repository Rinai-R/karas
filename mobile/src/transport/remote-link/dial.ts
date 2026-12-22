import type {
  RemoteBinding,
  RemoteTokens
} from '../../../../src/shared/remote-runtime/remote-link/contract'
import type { ConnectionLogSink } from '../../diagnostics/connection/connection-log-types'
import { translate } from '../../i18n/mobile-i18n'
import type { RemoteDiagnostics } from '../../../../src/shared/remote-runtime/remote-link/diagnostics'
import type { HostProfile } from '../../host-catalog/host-profile'
import { connect, type ConnectOptions } from '../rpc/direct-rpc-connect'
import type { RpcClient } from '../rpc/rpc-client-contract'
import { remoteConnectionPath, type RemoteConnectionPath } from './path'

export const LAN_HEAD_START_MS = 2_500
export const REMOTE_AUTH_TIMEOUT_MS = 90_000

type Target = Pick<HostProfile, 'deviceToken' | 'publicKeyB64' | 'endpoint'>

export function dialRemote(args: {
  host: Target
  binding: RemoteBinding
  saveTokens: (tokens: RemoteTokens) => Promise<void>
  options: Omit<ConnectOptions, 'openStream' | 'onLog'>
  onLog: ConnectionLogSink
  diagnose?: RemoteDiagnostics
  onTerminal: (reset: () => void) => void
}): RpcClient {
  const { host, binding, onLog } = args
  let path: RemoteConnectionPath = 'remote'
  const client = connect(host.endpoint, host.deviceToken, host.publicKeyB64, {
    ...args.options,
    onLog: (entry) => onLog({ ...entry, path }),
    openStream: async (signal) => {
      path = 'remote'
      const { openRemoteStream, closeRemoteClient } = await import('./client')
      if (signal.aborted) {
        throw new Error('Remote dial cancelled')
      }
      try {
        return await openRemoteStream(
          binding,
          args.saveTokens,
          (next) => {
            if (signal.aborted) {
              return
            }
            path = remoteConnectionPath(next)
          },
          signal,
          args.diagnose
        )
      } catch (error) {
        if (!signal.aborted) {
          const reason = error instanceof Error ? error.message : ''
          const terminal =
            reason === 'CONNECTION_REPLACED' ||
            reason === 'DEVICE_REVOKED' ||
            reason === 'AUTH_INVALID'
          onLog({
            id: 'remote-failed-' + Date.now(),
            ts: Date.now(),
            level: 'warn',
            code: 'remote-dial-failed',
            message: translate(
              'connection.connectionPathLabel.remoteFailed',
              'The remote connection failed.'
            ),
            detail: terminal ? reason : undefined,
            path
          })
          if (terminal) {
            // Keep the pool's refusal latched until the owner explicitly reconnects.
            args.onTerminal(() => closeRemoteClient(binding.local.deviceId))
          }
        }
        throw error
      }
    }
  })
  client.getActivePath = () => path
  // RemoteRpcSocket aborts only its stream. The pool releases the link after the last user leaves.
  return client
}
