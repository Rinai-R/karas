import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { installFakeAppEnvironment } from '../../../config/scripts/test-runtime/environment/vitest-host-ports-setup'
import { getDefaultSettings } from '../../shared/orca-profiles/constants'
import type { GlobalSettings } from '../../shared/settings/global-settings-types'
import { KARAS_CLOUD_TEAM_POLICY_FLAGS } from '../../shared/orca-profiles/orca-cloud-team-policy'
import type { Store } from '../persistence/loading-store/store'
import { setMainHttpClient } from '../network/http-client'
import {
  getOrcaCloudAuthConfig,
  getOrcaPushGatewayUrl
} from '../orca-profiles/cloud-auth/profile-cloud-auth-config'
import {
  getActiveManagedAuthGate,
  initializeActiveTeamProfile,
  isActiveManagedAuthBlocked,
  isTeamFeatureBlocked
} from '../orca-profiles/cloud-auth/active-team-capabilities'
import {
  initializeManagedPolicy,
  isDeviceManaged,
  isSignInRequiredByManagedPolicy,
  resetManagedPolicyStateForTests
} from '../orca-profiles/managed-policy/managed-policy-state'
import { createDefaultLocalOrcaProfile } from '../../shared/orca-profiles/orca-profiles'
import { submitFeedback } from '../ipc/feedback/feedback'
import { resolveDiagnosticTokenEndpoint } from '../observability/diagnostic-upload-endpoint'
import { fetchNudge } from '../updater/nudges/nudge-campaign'
import { fetchChangelog } from '../updater/releases/updater-changelog'
import { PluginInstallStatsService } from '../plugins/catalog/plugin-install-stats-service'
import { initTelemetry, isTelemetryEnabled, shutdownTelemetry, track } from './client'
import { resolveConsent } from './consent'

function makeStore(): Store {
  let settings: GlobalSettings = {
    ...getDefaultSettings('/home'),
    telemetry: {
      optedIn: true,
      installId: '11111111-1111-4111-8111-111111111111',
      existedBeforeTelemetryRelease: false
    }
  }
  const stub: Pick<Store, 'getSettings' | 'updateSettings'> = {
    getSettings: () => settings,
    updateSettings: (patch: Partial<GlobalSettings>) => {
      settings = { ...settings, ...patch }
      return settings
    }
  }
  // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: test stub provides only Store methods touched by initTelemetry.
  return stub as unknown as Store
}

describe('local-first debloat invariants (zero official telemetry, cloud auth, or managed gates)', () => {
  let fetchCalls: string[] = []

  beforeEach(() => {
    fetchCalls = []
    installFakeAppEnvironment({ isPackaged: () => true })
    setMainHttpClient({
      proxySession: () => null,
      fetch: async (url) => {
        fetchCalls.push(String(url))
        return new Response('{}', { status: 200 })
      }
    })
  })

  afterEach(async () => {
    await shutdownTelemetry()
    resetManagedPolicyStateForTests()
    setMainHttpClient(null)
    installFakeAppEnvironment()
    vi.unstubAllGlobals()
    vi.unstubAllEnvs()
  })

  it('keeps telemetry permanently disabled even when build identity and write key are set', () => {
    vi.stubGlobal('KARAS_BUILD_IDENTITY', 'stable')
    vi.stubGlobal('KARAS_POSTHOG_WRITE_KEY', 'phc_should_never_activate')
    const store = makeStore()
    let scheduled = false
    initTelemetry(store, () => {
      scheduled = true
    })

    expect(scheduled).toBe(false)
    expect(isTelemetryEnabled()).toBe(false)
    expect(track('app_opened', {})).toBe(false)
    expect(resolveConsent(store.getSettings())).toEqual({
      effective: 'disabled',
      reason: 'karas_disabled'
    })
    expect(fetchCalls).toEqual([])
  })

  it('disables Karas Cloud sign-in, official push default, and managed/team feature gates', async () => {
    expect(getOrcaCloudAuthConfig({}, true, false).configured).toBe(false)
    expect(
      getOrcaCloudAuthConfig(
        { KARAS_CLOUD_API_URL: 'https://login.onorca.dev', KARAS_CLOUD_CLIENT_ID: 'karas-desktop' },
        true,
        false
      ).configured
    ).toBe(false)
    expect(getOrcaPushGatewayUrl({}, true)).toBe('')

    const managedState = await initializeManagedPolicy()
    expect(managedState).toEqual({ status: 'none' })
    expect(isDeviceManaged()).toBe(false)
    expect(isSignInRequiredByManagedPolicy()).toBe(false)

    const profile = {
      ...createDefaultLocalOrcaProfile(1),
      cloud: {
        userId: 'u1',
        cloudProfileId: 'cp1',
        email: 'user@example.test',
        activeOrgId: 'org1',
        linkedAt: 1
      }
    }
    const finish = initializeActiveTeamProfile('/karas', profile)
    finish({
      accessToken: 'a',
      refreshToken: 'r',
      expiresAt: 9999999999999,
      identity: { userId: 'u1', cloudProfileId: 'cp1' },
      capabilities: {
        flags: { team_settings: true, 'relay.use': false, 'desktop.bots': false },
        teamPolicy: { orgIds: ['org1'] },
        refreshedAt: 1
      }
    })
    expect(getActiveManagedAuthGate()).toBeUndefined()
    expect(isActiveManagedAuthBlocked()).toBe(false)
    expect(isTeamFeatureBlocked(KARAS_CLOUD_TEAM_POLICY_FLAGS.mobileRelay)).toBe(false)
    expect(isTeamFeatureBlocked(KARAS_CLOUD_TEAM_POLICY_FLAGS.bots)).toBe(false)
  })

  it('never sends outbound HTTP requests for feedback, diagnostic upload, nudges, changelog, or plugin install stats', async () => {
    const feedbackResult = await submitFeedback({
      feedback: 'hello',
      submitAnonymously: true,
      githubLogin: null,
      githubEmail: null
    })
    expect(feedbackResult.ok).toBe(false)

    vi.stubGlobal('KARAS_BUILD_IDENTITY', 'stable')
    vi.stubGlobal('KARAS_DIAGNOSTICS_TOKEN_URL', 'https://orca.dev/token')
    vi.stubEnv('KARAS_DIAGNOSTICS_TOKEN_URL', 'https://orca.dev/token')
    expect(resolveDiagnosticTokenEndpoint()).toBeNull()

    expect(await fetchNudge()).toBeNull()
    expect(await fetchChangelog('1.5.0', '1.4.0')).toBeNull()

    const statsService = new PluginInstallStatsService({
      pluginsDataDir: '/tmp/karas-debloat-stats-test',
      isFetchAllowed: () => true
    })
    expect(await statsService.getInstallCounts()).toEqual({})
    await statsService.settled()

    expect(fetchCalls).toEqual([])
  })

  it('removes posthog-node from package.json and main bundle dependencies', () => {
    const repoRoot = join(import.meta.dirname, '../../..')
    const pkgText = readFileSync(join(repoRoot, 'package.json'), 'utf8')
    expect(pkgText).not.toContain('"posthog-node"')
    const bundled = readFileSync(
      join(repoRoot, 'config/build-plugins/bundled-main-dependencies.ts'),
      'utf8'
    )
    expect(bundled).not.toContain('posthog-node')
  })
})
