import type { GitHubWorkItem } from '../../../../../../shared/github/work-items/work-item-types'
import type { GitHubRepositoryIdentity as GitHubOwnerRepo } from '../../../../../../shared/github/repositories/repository-identity'
import {
  getTaskSourceCacheScope,
  type TaskSourceContext
} from '../../../../../../shared/work-items/task-source-context'
import {
  deleteLastConfirmedClientValue,
  getLastConfirmedClientValue,
  setLastConfirmedClientValue
} from './task-page-github-confirmed-client-values'
/** Revert a failed edit only while the dialog still owns its state. */
export function assertTaskPageGitHubDialogStateAuthority(args: {
  repoId: string
  itemId: string
  state: GitHubWorkItem['state']
  sourceContext?: TaskSourceContext | null
  ownerRepo?: GitHubOwnerRepo | null
}): { revert: () => boolean } {
  const sourceScope =
    args.sourceContext?.provider === 'github' ? getTaskSourceCacheScope(args.sourceContext) : null
  const previous = getLastConfirmedClientValue(
    sourceScope,
    args.repoId,
    args.itemId,
    args.ownerRepo
  )
  setLastConfirmedClientValue(sourceScope, args.repoId, args.itemId, args.state, args.ownerRepo)
  return {
    revert: () => {
      const current = getLastConfirmedClientValue(
        sourceScope,
        args.repoId,
        args.itemId,
        args.ownerRepo
      )
      // An accepted record or newer mutation owns the state now.
      if (current !== args.state) {
        return false
      }
      if (previous === undefined) {
        deleteLastConfirmedClientValue(sourceScope, args.repoId, args.itemId, args.ownerRepo)
      } else {
        setLastConfirmedClientValue(sourceScope, args.repoId, args.itemId, previous, args.ownerRepo)
      }
      return true
    }
  }
}
