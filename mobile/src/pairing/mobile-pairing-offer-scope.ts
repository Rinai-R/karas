import type { PairingOffer } from '../../../src/shared/remote-runtime/pairing/mobile-relay-pairing-offer'

/** A runtime-scope link pairs as another Karas: the host refuses the phone's capabilities and hides its chats. */
export class RuntimeAccessLinkError extends Error {
  constructor() {
    super('pairing link is for another Karas client, not Karas Mobile')
  }
}

// Only the code-confirmed flow can exchange a remote QR's ticket.
export function assertLocalPairingOffer(offer: PairingOffer): void {
  assertMobilePairingOffer(offer)
  if (offer.remote) {
    throw new Error('Remote pairing requires desktop approval')
  }
}
export function assertMobilePairingOffer(offer: PairingOffer): void {
  if (offer.scope === 'runtime') {
    throw new RuntimeAccessLinkError()
  }
}
