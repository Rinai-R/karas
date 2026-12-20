import { expect, it } from 'vitest'
import { getDevInstanceIdentity, getPreReadyAppName } from './dev-instance-identity'

it('isolates a local Mac package from the release Keychain and keeps its service stable', () => {
  const identity = getDevInstanceIdentity(false)
  const first = getPreReadyAppName(identity, 'darwin', '1.2.3-local.100.abcdef123456')
  expect(first).toBe('Karas Local')
  expect(getPreReadyAppName(identity, 'darwin', '1.2.4-beta.local.200.0123456789ab')).toBe(first)
  expect(identity.appName).toBe('Karas')
})

it('preserves the bundle name for releases, forks and other platforms', () => {
  const identity = getDevInstanceIdentity(false)
  expect(getPreReadyAppName(identity, 'darwin', '1.2.3')).toBeUndefined()
  expect(getPreReadyAppName(identity, 'darwin', '1.2.3-local.preview')).toBeUndefined()
  expect(getPreReadyAppName(identity, 'linux', '1.2.3-local.100.abcdef123456')).toBeUndefined()
  expect(getPreReadyAppName(getDevInstanceIdentity(true), 'darwin', '1.2.3')).toBe('Karas Dev')
})
