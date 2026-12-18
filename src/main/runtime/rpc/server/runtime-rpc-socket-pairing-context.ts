import type { DesktopPairingConnectionSource } from '../../../../shared/remote-runtime/pairing/desktop-pairing-notification'
import type { PairingRpcContext } from '../core'
import type {
  AuthenticatedMobileSocket,
  MobileSocketTransportMetadata
} from '../mobile/mobile-socket-wiring'
import type { MobileRelayPairingProvider } from './runtime-rpc-pairing-types'

export function desktopPairingSource(
  transport: MobileSocketTransportMetadata
): DesktopPairingConnectionSource {
  if (transport.transport === 'relay') {
    return 'relay'
  }
  // The bridge's loopback address says nothing about the phone's network or its WebRTC/relay path.
  return transport.remoteMobileDeviceId !== undefined
    ? 'public'
    : (transport.sourceClass ?? 'private')
}

/** Relay pairing calls answer only for the socket that asked, so a phone can confirm only its own credential. */
export function socketPairingRpcContext(
  provider: MobileRelayPairingProvider | null,
  socket: AuthenticatedMobileSocket | undefined
): PairingRpcContext | undefined {
  if (!provider || !socket) {
    return undefined
  }
  const context = () => ({
    deviceId: socket.device.deviceId,
    connectionId: socket.connectionId,
    transport: socket.transport
  })
  return {
    getEndpoints: (params) => provider.getEndpoints(context(), params),
    provisionRelay: (params) => provider.provisionRelay(context(), params)
  }
}
