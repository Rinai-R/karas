import { afterEach, describe, expect, it } from 'vitest'
import {
  isDeviceManaged,
  isSignInRequiredByManagedPolicy,
  resetManagedPolicyStateForTests,
  setManagedPolicyStateForTests
} from './managed-policy-state'

afterEach(() => {
  resetManagedPolicyStateForTests()
})

describe('isSignInRequiredByManagedPolicy (disabled in local-first build)', () => {
  it('never marks a device as managed or forces sign-in', () => {
    setManagedPolicyStateForTests({
      status: 'active',
      policy: { requireSignIn: true, offlineGraceHours: 72, source: 'windows-registry' }
    })
    expect(isDeviceManaged()).toBe(false)
    expect(isSignInRequiredByManagedPolicy()).toBe(false)

    setManagedPolicyStateForTests({
      status: 'invalid',
      source: 'linux-etc',
      error: 'corrupt json'
    })
    expect(isDeviceManaged()).toBe(false)
    expect(isSignInRequiredByManagedPolicy()).toBe(false)
  })
})
