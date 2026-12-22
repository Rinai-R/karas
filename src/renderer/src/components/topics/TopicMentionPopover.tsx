import type { JSX } from 'react'
import { X } from 'lucide-react'
import { cn } from '@/lib/class-names'
import { useTranslate } from '@/i18n/use-translate'
import type { TopicMemberRecord } from '../../../../shared/topics/topic-schema'

export type TopicMentionPopoverProps = {
  members: readonly TopicMemberRecord[]
  activeMentions: readonly string[]
  highlightedParticipantId: string | null
  resolveName: (member: TopicMemberRecord) => string
  onSelect: (member: TopicMemberRecord) => void
  onClose: () => void
}

/** Popover listing Topic members for @-mentions; read-only members are shown disabled so it is clear who wakes. */
export function TopicMentionPopover({
  members,
  activeMentions,
  highlightedParticipantId,
  resolveName,
  onSelect,
  onClose
}: TopicMentionPopoverProps): JSX.Element {
  const t = useTranslate()
  return (
    <div
      data-slot="topic-mention-popover"
      role="listbox"
      aria-label={t('topics.mentionMember', 'Mention a topic member')}
      className="absolute right-5 bottom-full left-5 z-20 mb-1.5 max-w-sm rounded-xl border border-border bg-popover/95 p-1.5 shadow-floating backdrop-blur-xl"
    >
      <div className="flex items-center justify-between px-2 py-1 text-2xs font-medium text-muted-foreground">
        <span>{t('topics.mutedHint', 'Muted members won’t wake')}</span>
        <button
          type="button"
          onClick={onClose}
          className="rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-foreground"
          aria-label={t('topics.closeMentions', 'Close mention picker')}
        >
          <X className="size-3" />
        </button>
      </div>
      <div className="scrollbar-sleek flex max-h-52 flex-col gap-0.5 overflow-y-auto">
        {members.map((member) => {
          const name = resolveName(member)
          const selected = activeMentions.includes(member.participantId)
          const highlighted = member.wakeable && highlightedParticipantId === member.participantId
          const isRemote = member.hostId !== 'local'
          return (
            <button
              key={`${member.hostId}:${member.participantId}`}
              type="button"
              role="option"
              aria-selected={selected}
              data-highlighted={highlighted ? 'true' : undefined}
              disabled={!member.wakeable}
              onClick={() => onSelect(member)}
              className={cn(
                'flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs transition-colors duration-150',
                member.wakeable
                  ? highlighted || selected
                    ? 'bg-accent text-foreground'
                    : 'cursor-pointer text-foreground hover:bg-accent/70'
                  : 'cursor-not-allowed text-muted-foreground/70 opacity-70'
              )}
            >
              <span className="min-w-0 flex-1 truncate font-medium">{name}</span>
              {isRemote ? (
                <span className="max-w-24 shrink-0 truncate rounded-full bg-secondary px-1.5 py-0.5 font-mono text-3xs text-muted-foreground">
                  {member.hostId}
                </span>
              ) : null}
              <span className="shrink-0 text-3xs text-muted-foreground">
                {!member.wakeable
                  ? t('topics.readOnly', 'Read-only')
                  : member.notificationMode === 'muted'
                    ? t('topics.muted', 'Muted')
                    : selected
                      ? t('topics.selected', 'Selected')
                      : t('topics.mentions', 'Mentions')}
              </span>
            </button>
          )
        })}
      </div>
    </div>
  )
}
