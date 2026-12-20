import { afterEach, describe, expect, it } from 'vitest'
import { createDefaultLocalOrcaProfile } from '../../../../shared/orca-profiles/orca-profiles'
import { initializeActiveTeamProfile } from '../../../orca-profiles/cloud-auth/active-team-capabilities'
import {
  resetManagedPolicyStateForTests,
  setManagedPolicyStateForTests
} from '../../../orca-profiles/managed-policy/managed-policy-state'
import { isRpcMethodAllowedUnderManagedGate, managedAuthRpcFence } from './managed-auth-rpc-fence'

const META = { runtimeId: 'test-runtime' }

afterEach(() => {
  resetManagedPolicyStateForTests()
})

describe('managedAuthRpcFence', () => {
  it('never blocks RPCs in this local-first build even when a managed policy is supplied', () => {
    const profile = createDefaultLocalOrcaProfile(1)
    initializeActiveTeamProfile('/tmp/karas-test', profile)(undefined)
    setManagedPolicyStateForTests({
      status: 'active',
      policy: {
        requireSignIn: true,
        allowedOrgIds: ['org_acme'],
        offlineGraceHours: 72,
        source: 'macos-mdm'
      }
    })

    expect(isRpcMethodAllowedUnderManagedGate('orcaAccount.signIn.start')).toBe(true)
    expect(isRpcMethodAllowedUnderManagedGate('status.get')).toBe(true)
    expect(isRpcMethodAllowedUnderManagedGate('workspace.list')).toBe(false)

    expect(
      managedAuthRpcFence({ id: '0', method: 'status.get', params: {}, authToken: 'test' }, META)
    ).toBeNull()
    expect(
      managedAuthRpcFence(
        { id: '2', method: 'workspace.list', params: {}, authToken: 'test' },
        META
      )
    ).toBeNull()
  })
})
