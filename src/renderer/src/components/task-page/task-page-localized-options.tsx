import { createLocalizedCatalog } from '@/i18n/localized-catalog'
import { translate } from '@/i18n/i18n'
import type { GitHubPRStateChip, GitHubPRWhoChip } from './github/listing/task-page-pr-chips'

export const getGitHubPRStateChips = createLocalizedCatalog(
  (): { id: GitHubPRStateChip; label: string }[] => [
    { id: 'open', label: translate('auto.components.TaskPage.606a85c774', 'Open') },
    { id: 'merged', label: translate('auto.components.TaskPage.37a82eaaf8', 'Merged') },
    { id: 'closed', label: translate('auto.components.TaskPage.d09bf34db7', 'Closed') },
    { id: 'all', label: translate('auto.components.TaskPage.c2268a9982', 'All') }
  ]
)

export const getGitHubPRWhoChips = createLocalizedCatalog(
  (): { id: GitHubPRWhoChip; label: string }[] => [
    {
      id: 'everyone',
      label: translate('auto.components.TaskPage.gitlabInvolvementEveryone', 'Everyone')
    },
    { id: 'mine', label: translate('auto.components.TaskPage.7698af5263', 'Mine') },
    {
      id: 'reviewing',
      label: translate('auto.components.TaskPage.gitlabInvolvementReviewing', 'Reviewing')
    }
  ]
)
