import { afterEach, describe, expect, it } from 'vitest'
import { installFakeAppEnvironment } from '../../../../config/scripts/test-runtime/environment/vitest-host-ports-setup'
import { hasAppEnvironment } from '../../../shared/app-lifecycle/app-environment'
import {
  allowsPlaintextOrcaCloudSession,
  getOrcaCloudAuthConfig,
  getOrcaPushGatewayUrl,
  isOrcaCloudDevAuthEnabled
} from './profile-cloud-auth-config'

const DEV_OVERRIDES = {
  KARAS_CLOUD_API_URL: 'http://127.0.0.1:8787',
  KARAS_CLOUD_CLIENT_ID: 'local-client',
  KARAS_CLOUD_DEV_AUTH: '1',
  KARAS_CLOUD_ALLOW_PLAINTEXT_SESSION: '1'
}

describe('Karas cloud auth config in local-first build', () => {
  afterEach(() => installFakeAppEnvironment())

  it('keeps Karas Cloud auth and dev auth disabled in both packaged and unpackaged hosts', () => {
    installFakeAppEnvironment({ isPackaged: () => true })

    expect(isOrcaCloudDevAuthEnabled(DEV_OVERRIDES)).toBe(false)
    expect(allowsPlaintextOrcaCloudSession(DEV_OVERRIDES)).toBe(false)
    expect(getOrcaCloudAuthConfig(DEV_OVERRIDES).configured).toBe(false)
    expect(getOrcaCloudAuthConfig({}).configured).toBe(false)
    expect(getOrcaPushGatewayUrl({})).toBe('')
    expect(getOrcaPushGatewayUrl({ KARAS_PUSH_GATEWAY_URL: 'http://127.0.0.1:9000' })).toBe('')
    expect(getOrcaPushGatewayUrl({ KARAS_PUSH_GATEWAY_URL: 'https://push.example.test' })).toBe(
      'https://push.example.test'
    )

    installFakeAppEnvironment({ isPackaged: () => false })
    expect(isOrcaCloudDevAuthEnabled(DEV_OVERRIDES)).toBe(false)
    expect(allowsPlaintextOrcaCloudSession(DEV_OVERRIDES)).toBe(false)
    expect(getOrcaCloudAuthConfig(DEV_OVERRIDES).configured).toBe(false)
    expect(getOrcaPushGatewayUrl({ KARAS_PUSH_GATEWAY_URL: 'http://127.0.0.1:9000' })).toBe(
      'http://127.0.0.1:9000'
    )
  })

  it('stays unconfigured when no app environment is installed', () => {
    Reflect.deleteProperty(globalThis, Symbol.for('karas.host.appEnvironment'))
    expect(hasAppEnvironment()).toBe(false)
    expect(isOrcaCloudDevAuthEnabled(DEV_OVERRIDES)).toBe(false)
    expect(getOrcaCloudAuthConfig({}).configured).toBe(false)
  })
})
