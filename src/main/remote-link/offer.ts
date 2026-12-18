import { decodePairingOffer, encodePairingOffer } from '../../shared/remote-runtime/pairing/pairing'
import { createHostOffer, cancelHostOffer } from '../../shared/remote-runtime/remote-link/pairing'
import type { RemoteHostOffer } from '../../shared/remote-runtime/remote-link/contract'
import type { RemoteStatus } from '../../shared/remote-runtime/remote-link/desktop'
import type { OrcaRuntimeRpcServer } from '../runtime/rpc/server/runtime-rpc'
import {
  requestMobilePairingOffer,
  type PairingOfferServer
} from '../runtime/rpc/server/pairing/pairing-offer-requests'
import { MOBILE_PAIRING_OFFER_TTL_MS } from '../runtime/rpc/server/pairing/pairing-offer-expiry'
import { encodeMobilePairingQr } from '../runtime/rpc/server/pairing/mobile-pairing-qr'
import { mintDeviceCredential } from '../runtime/rpc/server/pairing/device-credential'

export type PendingOffer = {
  offer: RemoteHostOffer
  deviceId: string
  deviceToken: string
  status: RemoteStatus & { expiresAt: number }
}

export function cancelRemoteOffer(offer: RemoteHostOffer): void {
  // Local cancellation is final even when the network is down. The server ticket expires independently.
  void cancelHostOffer(offer).catch((error: unknown) => {
    if (!(error instanceof Error)) {
      throw error
    }
    console.warn('[mobile] Unable to cancel the remote invitation on the server')
  })
}

export async function newRemoteOffer(
  rpc: PairingOfferServer & Pick<OrcaRuntimeRpcServer, 'discardPendingMobilePairingDevice'>,
  server: string,
  signal: AbortSignal
): Promise<PendingOffer> {
  const offer = await createHostOffer(server, signal)
  let pendingDevice: string | undefined
  try {
    signal.throwIfAborted()
    const options = {
      connectionMode: 'local-only' as const,
      rotate: true,
      offerTtlMs: MOBILE_PAIRING_OFFER_TTL_MS
    }
    const direct = await requestMobilePairingOffer(rpc, options)
    if (!direct.available) {
      signal.throwIfAborted()
    }
    // Without a usable LAN interface the encrypted link still reaches the local listener.
    const local =
      !direct.available && direct.reason === 'invalid_advertised_endpoint'
        ? await rpc.createMobilePairingOffer({
            ...options,
            address: null,
            exposure: 'as-bound',
            reach: 'relay'
          })
        : direct
    if (!local.available) {
      throw new Error('Mobile pairing unavailable')
    }
    pendingDevice = local.deviceId
    signal.throwIfAborted()
    const expiresAt = Math.min(local.offerExpiresAt ?? Infinity, offer.invite.expiresAt)
    // Never publish a redeemable LAN bearer before the eight-digit challenge succeeds.
    const { token: deviceToken } = mintDeviceCredential()
    const pairingUrl = encodePairingOffer({
      ...decodePairingOffer(local.pairingUrl),
      deviceToken,
      scope: 'mobile',
      remote: offer.invite
    })
    const qr = await encodeMobilePairingQr(pairingUrl)
    signal.throwIfAborted()
    if (!qr.ok || expiresAt <= Date.now()) {
      throw new Error('Invitation unavailable')
    }
    return {
      offer,
      deviceId: local.deviceId,
      deviceToken,
      status: { state: 'pairing', server, pairingUrl, qrDataUrl: qr.qrDataUrl, expiresAt }
    }
  } catch (error) {
    cancelRemoteOffer(offer)
    if (pendingDevice) {
      rpc.discardPendingMobilePairingDevice(pendingDevice)
    }
    throw error
  }
}
