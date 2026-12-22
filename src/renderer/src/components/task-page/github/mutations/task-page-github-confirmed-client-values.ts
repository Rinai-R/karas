import type { GitHubRepositoryIdentity as GitHubOwnerRepo } from '../../../../../../shared/github/repositories/repository-identity'
import { githubRepoIdentityKey } from '../../../../../../shared/github/repositories/repository-identity-key'

function confirmedKey(sourceScope: string | null, repoId: string, itemId: string): string {
  return `${sourceScope ?? ''}\0${repoId}\0${itemId}`
}

const lastConfirmedClientValues = new Map<
  string,
  { value: unknown; ownerRepo?: GitHubOwnerRepo | null }
>()

export function getLastConfirmedClientValue(
  sourceScope: string | null,
  repoId: string,
  itemId: string,
  ownerRepo?: GitHubOwnerRepo | null
): unknown {
  const entry = lastConfirmedClientValues.get(confirmedKey(sourceScope, repoId, itemId))
  if (
    ownerRepo !== undefined &&
    entry?.ownerRepo &&
    (!ownerRepo || githubRepoIdentityKey(ownerRepo) !== githubRepoIdentityKey(entry.ownerRepo))
  ) {
    return undefined
  }
  return entry?.value
}
export function setLastConfirmedClientValue(
  sourceScope: string | null,
  repoId: string,
  itemId: string,
  value: unknown,
  ownerRepo?: GitHubOwnerRepo | null
): void {
  lastConfirmedClientValues.set(confirmedKey(sourceScope, repoId, itemId), { value, ownerRepo })
}
export function deleteLastConfirmedClientValue(
  sourceScope: string | null,
  repoId: string,
  itemId: string,
  ownerRepo?: GitHubOwnerRepo | null
): void {
  if (
    ownerRepo !== undefined &&
    getLastConfirmedClientValue(sourceScope, repoId, itemId, ownerRepo) === undefined
  ) {
    return
  }
  lastConfirmedClientValues.delete(confirmedKey(sourceScope, repoId, itemId))
}
