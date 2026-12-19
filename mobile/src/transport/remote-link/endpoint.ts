import { waitForPromiseWithSignal } from '../../../../src/shared/concurrency/abort-signal-reason'
import type { HostProfile } from '../../host-catalog/host-profile'
import type { ConnectionLogSink } from '../../diagnostics/connection/connection-log-types'
import { readRemoteBinding, saveRemoteTokens } from '../../host-credentials/remote-binding'
import { prepareMobileDeviceKeyAuthSession } from '../encryption/mobile-device-key-auth-session'
import {
  directPathForEndpoint,
  openAuthenticatedDirectEndpoint
} from '../relay/mobile-direct-endpoint-probe'
import type { StableLogicalRpcClient } from '../connection/stable-logical-rpc-client'
import type { ForegroundNudgeReason } from '../connection/connection-state'
import { isUnreachableFromPhone } from '../connection/undialable-direct-endpoint'
import type { RpcClient } from '../rpc/rpc-client-contract'
import { dialRemote, LAN_HEAD_START_MS, REMOTE_AUTH_TIMEOUT_MS } from './dial'
import { isRemoteConnectionPath } from './path'
import { mobileRemoteDiagnostics } from './diagnostics'

// The active RPC client owns its reconnect schedule. Only replace it after the
// other route authenticates. This preserves subscriptions and delivery uncertainty.
export function remoteEndpoint(args: {
  logical: StableLogicalRpcClient
  host: HostProfile
  endpoint: () => string
  openDirect: (endpoint: string) => RpcClient
  onLog: ConnectionLogSink
}) {
  const { logical, host, onLog } = args
  const diagnose = mobileRemoteDiagnostics(onLog)
  let stopped = false
  let foreground = true
  let held = true
  let suspended = false
  let resetTerminal: (() => void) | undefined
  let timer: ReturnType<typeof setTimeout> | undefined
  let pending: AbortController | undefined
  let unsubscribe: (() => void) | undefined
  const onRemote = () => isRemoteConnectionPath(logical.getActivePath())
  const running = () => !stopped && foreground && held
  function cancel() {
    clearTimeout(timer)
    timer = undefined
    pending?.abort()
  }
  function schedule(delay?: number) {
    if (!running() || pending || timer || logical.getState() === 'auth-failed') {
      return
    }
    if (onRemote() && !suspended) {
      if (isUnreachableFromPhone(args.endpoint())) {
        return
      }
      delay ??= logical.getState() === 'connected' ? 30_000 : 0
    } else {
      if (
        logical.getState() === 'connected' ||
        (resetTerminal && (!suspended || isUnreachableFromPhone(args.endpoint())))
      ) {
        return
      }
      delay ??=
        isUnreachableFromPhone(args.endpoint()) || logical.getState() === 'reconnecting'
          ? 0
          : LAN_HEAD_START_MS
    }
    timer = setTimeout(() => {
      timer = undefined
      void switchPath()
    }, delay)
  }
  function stateChanged() {
    if (logical.getState() === 'connected' && !onRemote()) {
      cancel()
    }
    if (logical.getState() === 'reconnecting') {
      clearTimeout(timer)
      timer = undefined
    }
    schedule()
  }
  async function switchPath() {
    const controller = new AbortController()
    pending = controller
    const { signal } = controller
    const direct = onRemote() && !suspended
    const timeout = setTimeout(() => controller.abort(), REMOTE_AUTH_TIMEOUT_MS + 10_000)
    try {
      const endpoint = args.endpoint()
      if (direct || suspended) {
        if (!isUnreachableFromPhone(endpoint)) {
          const client = await openAuthenticatedDirectEndpoint(
            () => args.openDirect(endpoint),
            LAN_HEAD_START_MS,
            signal
          )
          if (client) {
            await logical.migrateTo(
              client,
              directPathForEndpoint(endpoint),
              LAN_HEAD_START_MS,
              () => signal.aborted
            )
            suspended = false
            return
          }
        }
        if (direct || resetTerminal || signal.aborted) {
          return
        }
      }
      logical.setRecoveryPath('remote')
      const binding = await waitForPromiseWithSignal(readRemoteBinding(host, signal), signal)
      if (signal.aborted) {
        return
      }
      const candidate = dialRemote({
        host,
        binding,
        onLog,
        diagnose,
        options: {
          hostId: host.id,
          prepareDeviceKeyAuth: (allowDeviceKey) =>
            prepareMobileDeviceKeyAuthSession({
              hostId: host.id,
              allowDeviceKey,
              deviceToken: host.deviceToken
            })
        },
        saveTokens: async (tokens) => {
          await saveRemoteTokens(host, binding.local.deviceId, tokens)
          binding.tokens = tokens
        },
        onTerminal: (reset) => {
          resetTerminal = reset
          if (onRemote() && !suspended) {
            suspended = true
            logical.suspendActiveSession()
            schedule(0)
          } else {
            controller.abort()
          }
        }
      })
      await logical.migrateTo(
        candidate,
        'remote',
        REMOTE_AUTH_TIMEOUT_MS,
        () => signal.aborted || logical.getState() === 'connected',
        (check) => {
          signal.addEventListener('abort', check)
          return () => signal.removeEventListener('abort', check)
        }
      )
      suspended = false
    } catch (error) {
      if (!signal.aborted) {
        if (!(error instanceof Error)) {
          throw error
        }
        onLog({
          id: 'route-failed-' + Date.now(),
          ts: Date.now(),
          level: 'warn',
          message: direct ? 'Local connection failed' : 'Remote connection failed',
          code: direct ? undefined : 'remote-dial-failed',
          path: direct ? directPathForEndpoint(args.endpoint()) : 'remote'
        })
      }
    } finally {
      clearTimeout(timeout)
      logical.setRecoveryPath(null)
      pending = undefined
      schedule(
        signal.aborted ? undefined : onRemote() && (!suspended || resetTerminal) ? 30_000 : 5_000
      )
    }
  }
  function setForeground(active: boolean) {
    foreground = active
    if (!active) {
      if (pending || (onRemote() && !suspended)) {
        diagnose({ event: 'suspended', reason: 'app-background' })
      }
      cancel()
      if (onRemote() && !suspended) {
        suspended = true
        logical.suspendActiveSession()
      }
    } else {
      schedule(suspended ? 0 : undefined)
    }
  }
  return {
    async start() {
      unsubscribe = logical.onStateChange(stateChanged)
      schedule()
    },
    setForeground,
    setHeld(next: boolean) {
      held = next
      if (next) {
        schedule()
      } else {
        cancel()
      }
    },
    demand() {
      schedule()
    },
    nudge(reason: ForegroundNudgeReason) {
      if (reason !== 'network-change') {
        setForeground(true)
      }
      if (reason !== 'focus') {
        clearTimeout(timer)
        timer = undefined
        schedule(0)
      }
    },
    stop() {
      stopped = true
      unsubscribe?.()
      resetTerminal?.()
      cancel()
    }
  }
}
