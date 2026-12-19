import { waitForPromiseWithSignal } from '../../../../src/shared/concurrency/abort-signal-reason'
import type { HostProfile } from '../../host-catalog/host-profile'
import type { ConnectionLogSink } from '../../diagnostics/connection/connection-log-types'
import { readRemoteBinding, saveRemoteTokens } from '../../host-credentials/remote-binding'
import { prepareMobileDeviceKeyAuthSession } from '../encryption/mobile-device-key-auth-session'
import {
  directPathForEndpoint,
  openAuthenticatedDirectEndpoint
} from '../relay/mobile-direct-endpoint-probe'
import { RELAY_BACKGROUND_GRACE_MS } from '../relay/mobile-relay-background-grace'
import type { StableLogicalRpcClient } from '../connection/stable-logical-rpc-client'
import type { ForegroundNudgeReason } from '../connection/connection-state'
import { isUnreachableFromPhone } from '../connection/undialable-direct-endpoint'
import type { RpcClient } from '../rpc/rpc-client-contract'
import { STALE_REMOTE_DIAL_AGE_MS } from '../rpc/rpc-stale-dial'
import {
  dialRemote,
  LAN_HEAD_START_MS as LAN_PROBE_TIMEOUT_MS,
  REMOTE_AUTH_TIMEOUT_MS
} from './dial'
import { isRemoteConnectionPath } from './path'
import { mobileRemoteDiagnostics } from './diagnostics'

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
  let backgroundTimer: ReturnType<typeof setTimeout> | undefined
  let pending: AbortController | undefined
  let startedAt = 0
  let unsubscribe: (() => void) | undefined
  const onRemote = () => isRemoteConnectionPath(logical.getActivePath())

  function cancel() {
    clearTimeout(timer)
    timer = undefined
    pending?.abort()
  }

  function suspend() {
    suspended = true
    logical.suspendActiveSession()
  }

  function schedule(delay?: number) {
    const state = logical.getState()
    if (stopped || !foreground || !held || pending || timer || state === 'auth-failed') {
      return
    }
    if (onRemote() && (!suspended || resetTerminal)) {
      if (isUnreachableFromPhone(args.endpoint())) {
        return
      }
      delay ??= state === 'connected' ? 30_000 : 0
    } else if (state === 'connected' || resetTerminal) {
      return
    }
    timer = setTimeout(() => {
      timer = undefined
      void switchPath()
    }, delay ?? 0)
  }

  function stateChanged() {
    const state = logical.getState()
    if (state === 'connected') {
      // migrateTo publishes synchronously. Retire the other candidate before it can commit.
      suspended = false
      cancel()
    } else if (state === 'auth-failed') {
      cancel()
    } else if (state === 'reconnecting') {
      clearTimeout(timer)
      timer = undefined
    }
    schedule()
  }

  async function tryDirect(endpoint: string, signal: AbortSignal) {
    const client = await openAuthenticatedDirectEndpoint(
      () => args.openDirect(endpoint),
      LAN_PROBE_TIMEOUT_MS,
      signal
    )
    if (client) {
      await logical.migrateTo(
        client,
        directPathForEndpoint(endpoint),
        LAN_PROBE_TIMEOUT_MS,
        () => signal.aborted
      )
    }
  }

  async function tryRemote(controller: AbortController) {
    const { signal } = controller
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
          cancel()
          suspend()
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
      () => signal.aborted,
      (check) => {
        signal.addEventListener('abort', check)
        return () => signal.removeEventListener('abort', check)
      }
    )
  }

  async function switchPath() {
    const controller = new AbortController()
    pending = controller
    startedAt = Date.now()
    const { signal } = controller
    const timeout = setTimeout(() => controller.abort(), REMOTE_AUTH_TIMEOUT_MS + 10_000)
    const endpoint = args.endpoint()
    // At cold start the logical client's initial socket is already trying LAN. After
    // suspension neither socket exists. A live remote socket owns its own retries.
    const probe = onRemote() && !isUnreachableFromPhone(endpoint)
    const dial = !resetTerminal && (suspended || !onRemote())
    try {
      const [local, remote] = await Promise.allSettled([
        probe && tryDirect(endpoint, signal),
        dial && tryRemote(controller)
      ])
      if (!signal.aborted && (local.status === 'rejected' || remote.status === 'rejected')) {
        const remoteFailed = remote.status === 'rejected'
        onLog({
          id: 'route-failed-' + Date.now(),
          ts: Date.now(),
          level: 'warn',
          message: remoteFailed ? 'Remote connection failed' : 'Local connection failed',
          code: remoteFailed ? 'remote-dial-failed' : undefined,
          path: remoteFailed ? 'remote' : directPathForEndpoint(endpoint)
        })
      }
    } finally {
      clearTimeout(timeout)
      logical.setRecoveryPath(null)
      pending = undefined
      schedule(signal.aborted ? undefined : dial ? 5_000 : 30_000)
    }
  }

  function setForeground(active: boolean) {
    if (foreground === active) {
      return
    }
    foreground = active
    clearTimeout(backgroundTimer)
    if (active) {
      schedule(0)
      return
    }
    if (pending) {
      diagnose({ event: 'suspended', reason: 'app-background' })
    }
    cancel()
    if (onRemote() && !suspended) {
      if (logical.getState() === 'connected') {
        backgroundTimer = setTimeout(() => {
          diagnose({ event: 'suspended', reason: 'app-background' })
          suspend()
        }, RELAY_BACKGROUND_GRACE_MS)
      } else {
        suspend()
      }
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
        if (Date.now() - startedAt >= STALE_REMOTE_DIAL_AGE_MS) {
          pending?.abort()
        }
        schedule(0)
      }
    },
    stop() {
      stopped = true
      clearTimeout(backgroundTimer)
      unsubscribe?.()
      resetTerminal?.()
      cancel()
    }
  }
}
