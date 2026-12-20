import { cleanCloudServiceOrigin } from '../../../shared/network/cloud-service-url'

export function resolvePushGatewayOrigin(env: NodeJS.ProcessEnv, packaged: boolean): string {
  // Never dial push.onorca.dev by default; only use an explicit user-configured gateway.
  return cleanCloudServiceOrigin(env.KARAS_PUSH_GATEWAY_URL, !packaged) ?? ''
}
