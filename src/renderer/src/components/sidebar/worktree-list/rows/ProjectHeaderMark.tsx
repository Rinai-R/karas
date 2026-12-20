import { FolderGit2 } from 'lucide-react'
import { RepoMark, type RepoMarkRepo } from '@/components/repo/RepoMark'
import { RepoIconGlyph } from '@/components/repo/repo-icon'
import { DEFAULT_REPO_BADGE_COLOR } from '../../../../../../shared/repository/appearance/repo-badge-color'

export function ProjectHeaderMark({
  repo,
  headerColor
}: {
  repo: RepoMarkRepo
  headerColor: string | undefined
}): React.JSX.Element {
  if (!repo.repoIcon) {
    // Auto is stored as neutral grey. Let the sidebar theme supply its own neutral.
    const color = headerColor === DEFAULT_REPO_BADGE_COLOR ? undefined : headerColor
    return <FolderGit2 className="size-4" style={{ color }} />
  }
  if (repo.badgeColor && headerColor) {
    // Match the workspace cards' automatic colors and clash resolution.
    return <RepoMark repo={repo} size="md" />
  }
  return <RepoIconGlyph repoIcon={repo.repoIcon} className="size-4" iconClassName="size-3.5" />
}
