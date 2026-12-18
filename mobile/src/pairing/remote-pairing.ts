import type { PairingOffer } from '../../../src/shared/remote-runtime/pairing/mobile-relay-pairing-offer'
import { delayUnlessAborted } from '../../../src/shared/concurrency/abort-aware-delay'
import { pairPhone } from '../../../src/shared/remote-runtime/remote-link/pairing'
import type { ConnectionLogSink } from '../diagnostics/connection/connection-log-types'
import { isUnreachableFromPhone } from '../transport/connection/undialable-direct-endpoint'
import { openAuthenticatedDirectEndpoint } from '../transport/relay/mobile-direct-endpoint-probe'
import { connect } from '../transport/rpc/direct-rpc-connect'
import {
  dialRemote,
  LAN_HEAD_START_MS,
  REMOTE_AUTH_TIMEOUT_MS
} from '../transport/remote-link/dial'
import {
  startPreProfilePairing,
  type PreProfilePairingAttempt
} from './pre-profile-pairing-coordinator'
import { assertMobilePairingOffer } from './mobile-pairing-offer-scope'
import { assertPairingActive } from './pre-profile-pairing-commit'

// Only the confirmation screen can opt in. A QR scan alone never contacts a server.
export function startRemotePairing(args: {
  offer: PairingOffer
  showCode: (code: string | null) => void
  onLog: ConnectionLogSink
}): PreProfilePairingAttempt {
  const controller = new AbortController()
  const { signal } = controller
  let attempt: PreProfilePairingAttempt | undefined
  const active = () => assertPairingActive(() => signal.aborted)

  async function run() {
    const { offer, showCode, onLog } = args
    assertMobilePairingOffer(offer)
    const { remote, ...local } = offer
    if (!remote || offer.relay || offer.scope !== 'mobile') {
      throw new Error('Invalid remote invitation')
    }
    const binding = await pairPhone(
      remote,
      (code) => {
        if (!signal.aborted) {
          showCode(code)
        }
      },
      signal
    )
    active()
    showCode(null)
    // Approval can reach the phone just before the desktop activates its ticket.
    // Leave the normal authentication retry budget intact for slower hosts.
    await delayUnlessAborted(750, signal)
    active()
    let lan = isUnreachableFromPhone(local.endpoint)
      ? null
      : await openAuthenticatedDirectEndpoint(
          () => connect(local.endpoint, local.deviceToken, local.publicKeyB64, { onLog }),
          LAN_HEAD_START_MS,
          signal
        )
    try {
      active()
      // Reuse the authenticated socket. The ticket exchange and device-key registration
      // must run on the same E2EE session, including when the desktop is off LAN.
      attempt = startPreProfilePairing({
        offer: local,
        timeoutMs: REMOTE_AUTH_TIMEOUT_MS,
        connectOptions: { onLog },
        dependencies: {
          remoteBinding: binding,
          connectDirect: () => {
            if (lan) {
              const client = lan
              lan = null
              return client
            }
            return dialRemote({
              host: local,
              binding,
              options: {},
              onLog,
              saveTokens: async (tokens) => {
                binding.tokens = tokens
              },
              onTerminal: () => attempt?.dispose()
            })
          }
        }
      })
      return await attempt.result
    } finally {
      // The coordinator may have been cancelled before it took ownership of the dial.
      lan?.close()
    }
  }
  return {
    result: run(),
    get timedOut() {
      return attempt?.timedOut ?? false
    },
    dispose() {
      controller.abort()
      attempt?.dispose()
    }
  }
}
