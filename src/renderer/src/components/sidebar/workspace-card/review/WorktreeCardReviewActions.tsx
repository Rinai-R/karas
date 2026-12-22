import type { WorkspaceAttachment } from '../../../../../../shared/worktree/types'
import type { WorktreeCardPrDisplay } from './worktree-card-pr-display'
import { workspaceAttachmentProviderLabel } from '../metadata/worktree-attachment-editing'
import { Globe } from 'lucide-react'
import { DropdownMenuItem } from '@/components/ui/dropdown-menu'
import { WorktreeCardRowActionsMenu } from '../surface/WorktreeCardRowActionsMenu'
import { HostedReviewUnlinkMenuItem } from '@/components/source-control/HostedReviewUnlinkMenuItem'
import { useTranslate } from '@/i18n/use-translate'

export function WorktreeCardReviewActions({
  label,
  number,
  url,
  provider,
  open,
  onOpenChange,
  onOpenInBrowser,
  onUnlink,
  closeHover
}: {
  label: 'PR' | 'MR'
  number: number
  url?: string
  provider: string
  open?: boolean
  onOpenChange: (open: boolean) => void
  onOpenInBrowser?: (url: string) => void
  onUnlink?: () => void
  closeHover: () => void
}): React.JSX.Element | null {
  const t = useTranslate()
  if (!(url && onOpenInBrowser) && !onUnlink) {
    return null
  }
  return (
    <WorktreeCardRowActionsMenu
      label={t('auto.components.sidebar.WorktreeCardMeta.dbe2d18972', 'More {{value0}} actions', {
        value0: label
      })}
      open={open}
      onOpenChange={onOpenChange}
    >
      {url && onOpenInBrowser ? (
        <DropdownMenuItem
          onClick={() => {
            closeHover()
            onOpenInBrowser(url)
          }}
        >
          <Globe className="size-3.5" />
          {t('auto.components.sidebar.WorktreeCardMeta.openInOrcaBrowser', 'Open in Karas browser')}
        </DropdownMenuItem>
      ) : null}
      {onUnlink ? (
        <HostedReviewUnlinkMenuItem
          reviewLabel={label}
          reviewIdentifier={`${label === 'MR' ? '!' : '#'}${number}`}
          providerLabel={provider}
          onSelect={() => {
            closeHover()
            onUnlink()
          }}
        />
      ) : null}
    </WorktreeCardRowActionsMenu>
  )
}

export function WorktreeCardLinkedReviewActions({
  item,
  review,
  onOpenChange,
  onOpenInBrowser,
  onUnlink,
  closeHover
}: {
  item: WorkspaceAttachment
  review: WorktreeCardPrDisplay | null
  onOpenChange: (open: boolean) => void
  onOpenInBrowser?: (url: string) => void
  onUnlink?: () => void
  closeHover: () => void
}): React.JSX.Element {
  const url = item.url ?? review?.url
  const label = item.type === 'mr' ? 'MR' : 'PR'
  return (
    <WorktreeCardReviewActions
      label={label}
      number={item.number}
      provider={workspaceAttachmentProviderLabel(item)}
      onOpenChange={onOpenChange}
      url={url}
      onOpenInBrowser={onOpenInBrowser}
      onUnlink={onUnlink}
      closeHover={closeHover}
    />
  )
}
