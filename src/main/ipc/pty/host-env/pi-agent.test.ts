import { describe, expect, it } from 'vitest'
import { getInheritedAgentSessionStampEnvKeysToDelete } from './pi-agent'

const EXPECTED_HOST_CREDENTIAL_KEYS = [
  'KARAS_AZURE_DEVOPS_TOKEN',
  'KARAS_AZURE_DEVOPS_PAT',
  'KARAS_AZURE_DEVOPS_ACCESS_TOKEN',
  'KARAS_GITEA_TOKEN',
  'KARAS_BITBUCKET_ACCESS_TOKEN',
  'KARAS_BITBUCKET_API_TOKEN'
] as const

describe('getInheritedAgentSessionStampEnvKeysToDelete', () => {
  it('includes all Karas host credential keys unless overridden in spawnEnv', () => {
    const defaultDeletions = getInheritedAgentSessionStampEnvKeysToDelete(undefined)
    for (const key of EXPECTED_HOST_CREDENTIAL_KEYS) {
      expect(defaultDeletions).toContain(key)
    }

    const withOverride = getInheritedAgentSessionStampEnvKeysToDelete({
      KARAS_AZURE_DEVOPS_TOKEN: 'explicit-value'
    })
    expect(withOverride).not.toContain('KARAS_AZURE_DEVOPS_TOKEN')
    expect(withOverride).toContain('KARAS_AZURE_DEVOPS_PAT')
    expect(withOverride).toContain('KARAS_GITEA_TOKEN')
  })
})
