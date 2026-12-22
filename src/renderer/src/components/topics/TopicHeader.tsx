import type { JSX } from 'react'
import { Archive, Link2, PanelRight } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import {
  TOPIC_WAKE_BUDGET,
  type TopicLinkedItem,
  type TopicMemberRecord,
  type TopicRecord
} from '../../../../shared/topics/topic-schema'
import { formatBotItemNumber } from '../../../../shared/bots/bot-items'
import { participantAvatarTone, participantMonogram } from './topic-participant-utils'

export type TopicHeaderProps = {
  topic: TopicRecord
  ownerBotName: string
  nonHumanMembers: readonly TopicMemberRecord[]
  hostCount: number
  resolveMemberName: (member: TopicMemberRecord) => string
  archiving: boolean
  overviewVisible: boolean
  onToggleOverview: () => void
  onArchiveTopic?: (topicId: string) => void | Promise<void>
  item?: TopicLinkedItem
  onOpenItem?: (itemUid: string) => void
}

/** Header bar for a Topic: title, host/member counts, wake-budget pill, member monograms, archive, and overview toggle. */
export function TopicHeader({
  topic,
  ownerBotName,
  nonHumanMembers,
  hostCount,
  resolveMemberName,
  archiving,
  overviewVisible,
  onToggleOverview,
  onArchiveTopic,
  item,
  onOpenItem
}: TopicHeaderProps): JSX.Element {
  const isArchived = topic.status === 'archived'
  const itemUid = topic.itemUid
  const itemLabel = item ? `${formatBotItemNumber(item.number)} ${item.title}` : itemUid
  const wakeRatio = Math.min(100, Math.round((topic.wakesSpent / TOPIC_WAKE_BUDGET) * 100))

  return (
    <header
      data-slot="topic-header"
      className="flex min-w-0 shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-2 border-b border-border bg-background/80 px-5 py-2.5 backdrop-blur-md"
    >
      <div className="min-w-44 flex-1">
        <div className="flex min-w-0 items-center gap-2">
          <h2
            className="min-w-0 truncate text-sm font-semibold text-foreground"
            title={topic.title}
          >
            {topic.title}
          </h2>
          {isArchived ? (
            <Badge variant="compactMuted" className="shrink-0">
              Archived
            </Badge>
          ) : null}
        </div>
        <div className="mt-0.5 flex min-w-0 items-center gap-1.5 overflow-hidden text-2xs text-muted-foreground">
          <span className="min-w-0 shrink truncate" title={ownerBotName}>
            Hosted by {ownerBotName}
          </span>
          <span className="shrink-0" aria-hidden="true">
            ·
          </span>
          <span className="shrink-0 tabular-nums">
            {nonHumanMembers.length} {nonHumanMembers.length === 1 ? 'member' : 'members'}
            {hostCount > 1 ? ` · ${hostCount} hosts` : ''}
          </span>
          {itemUid ? (
            <>
              <span className="hidden shrink-0 @xl:inline" aria-hidden="true">
                ·
              </span>
              {onOpenItem ? (
                <button
                  type="button"
                  onClick={() => onOpenItem(itemUid)}
                  className="hidden max-w-36 min-w-0 items-center gap-1 font-mono text-2xs text-muted-foreground hover:text-foreground @xl:inline-flex"
                  title={itemLabel}
                >
                  <Link2 className="size-3 shrink-0" aria-hidden="true" />
                  <span className="truncate">{itemLabel}</span>
                </button>
              ) : (
                <span
                  className="hidden max-w-36 min-w-0 items-center gap-1 font-mono text-2xs @xl:inline-flex"
                  title={itemLabel}
                >
                  <Link2 className="size-3 shrink-0" aria-hidden="true" />
                  <span className="truncate">{itemLabel}</span>
                </span>
              )}
            </>
          ) : null}
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-2">
        {!isArchived ? (
          <div
            data-slot="topic-wake-budget"
            className={cn(
              'inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-2xs tabular-nums',
              topic.wakesPaused
                ? 'border-status-warning-border bg-status-warning-background text-status-warning-text'
                : 'border-border text-muted-foreground'
            )}
            title={`${topic.wakesSpent} of ${TOPIC_WAKE_BUDGET} agent wakes used before owner speaks`}
          >
            <span
              className="inline-block size-2.5 rounded-full"
              style={{
                background: `conic-gradient(${topic.wakesPaused ? 'var(--status-warning)' : 'currentColor'} ${wakeRatio}%, var(--border) 0)`
              }}
              aria-hidden="true"
            />
            <span>
              {topic.wakesPaused
                ? `Paused ${topic.wakesSpent}/${TOPIC_WAKE_BUDGET}`
                : `Wakes ${topic.wakesSpent}/${TOPIC_WAKE_BUDGET}`}
            </span>
          </div>
        ) : null}

        <div className="hidden items-center gap-1 @3xl:flex">
          {nonHumanMembers.slice(0, 5).map((member) => {
            const name = resolveMemberName(member)
            return (
              <span
                key={`${member.hostId}:${member.participantId}`}
                title={name}
                className={cn(
                  'inline-flex size-5 items-center justify-center rounded-md border bg-card text-3xs font-semibold',
                  participantAvatarTone(member.participantId, member.participantKind)
                )}
              >
                {participantMonogram(name)}
              </span>
            )
          })}
        </div>

        {!isArchived ? (
          <Button
            type="button"
            variant="ghost-muted"
            size="toolbar"
            disabled={archiving || !onArchiveTopic}
            onClick={() => {
              void onArchiveTopic?.(topic.id)
            }}
          >
            <Archive aria-hidden="true" />
            <span>{archiving ? 'Archiving…' : 'Archive'}</span>
          </Button>
        ) : null}

        <Button
          type="button"
          variant="ghost-muted"
          size="icon-sm"
          aria-label={overviewVisible ? 'Hide overview panel' : 'Show overview panel'}
          aria-pressed={overviewVisible}
          onClick={onToggleOverview}
        >
          <PanelRight className="size-4" aria-hidden="true" />
        </Button>
      </div>
    </header>
  )
}
