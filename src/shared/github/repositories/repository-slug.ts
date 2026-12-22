import { isGitHubOwnerSlug } from './owner-slug'
import type { GitHubRepositoryIdentity } from './repository-identity'

const REPOSITORY_SLUG_RE = /^[A-Za-z0-9._-]+$/

// Repository names become path segments in authenticated API requests.
export function isGitHubRepositoryName(value: unknown): value is string {
  return (
    typeof value === 'string' && value !== '.' && value !== '..' && REPOSITORY_SLUG_RE.test(value)
  )
}

export function parseGitHubRepositorySlug(slug: string): GitHubRepositoryIdentity | null {
  const [owner, repo, extra] = slug.split('/', 3)
  if (extra !== undefined || !isGitHubOwnerSlug(owner) || !isGitHubRepositoryName(repo)) {
    return null
  }
  return { owner, repo }
}
