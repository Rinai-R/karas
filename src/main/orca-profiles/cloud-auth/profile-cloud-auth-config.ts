import { resolvePushGatewayOrigin } from '../../runtime/push/push-gateway-origin'
import { getAppEnvironment, hasAppEnvironment } from '../../../shared/app-lifecycle/app-environment'
import { isDeviceManaged } from '../managed-policy/managed-policy-state'

export type OrcaCloudAuthConfig = {
  apiBaseUrl: string
  authorizeEndpoint: string
  sessionEndpoint: string
  refreshEndpoint: string
  capabilitiesEndpoint: string
  profileEndpoint: string
  orgEndpoint: string
  logoutEndpoint: string
  relayTokenEndpoint: string
  connectorTokenEndpoint: string
  relayDirectorUrl: string
  clientId: string
  scope: string
}

// Packaged main omits NODE_ENV; use packaged status to gate development overrides.
// No installed environment (a bare Node import) reads as unpackaged, as Electron's absent `app` did.
export function isPackagedOrcaBuild(): boolean {
  return hasAppEnvironment() && getAppEnvironment().isPackaged()
}

export function getOrcaCloudAuthConfig(
  _env: NodeJS.ProcessEnv = process.env,
  _packaged: boolean = isPackagedOrcaBuild(),
  _managed: boolean = isDeviceManaged()
): { configured: true; config: OrcaCloudAuthConfig } | { configured: false; setupMessage: string } {
  // Official Karas Cloud sign-in and account services are removed in this local-first build.
  return {
    configured: false,
    setupMessage: 'Karas Cloud sign-in is disabled in this local-first build.'
  }
}

/** Returns a user-configured push gateway origin, or empty string when none is configured. */
export function getOrcaPushGatewayUrl(
  env: NodeJS.ProcessEnv = process.env,
  packaged: boolean = isPackagedOrcaBuild()
): string {
  return resolvePushGatewayOrigin(env, packaged)
}

export function allowsPlaintextOrcaCloudSession(
  _env: NodeJS.ProcessEnv = process.env,
  _packaged: boolean = isPackagedOrcaBuild()
): boolean {
  return false
}

export function isOrcaCloudDevAuthEnabled(
  _env: NodeJS.ProcessEnv = process.env,
  _packaged: boolean = isPackagedOrcaBuild()
): boolean {
  return false
}
