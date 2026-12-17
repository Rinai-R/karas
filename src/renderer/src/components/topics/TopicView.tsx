import { useMemo } from 'react'
import type { ComponentProps, JSX } from 'react'
import { Archive, AtSign, Bot, Cpu, Link2, MessageSquare, Paperclip, User } from 'lucide-react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import type {
  TopicEventKind,
  TopicEventRecord,
  TopicMemberRecord,
  TopicParticipantKind,
  TopicRecord
} from '../../../../shared/topics/topic-schema'
import { TopicComposer } from './TopicComposer'
import type { TopicComposerSubmitPayload } from './TopicComposer'
import { TopicMemberBar } from './TopicMemberBar'
import { TopicPausedNotice } from './TopicPausedNotice'

export type TopicViewProps = {
  topic: TopicRecord
  members: readonly TopicMemberRecord[]
  events: readonly TopicEventRecord[]
  onPostEvent?: (payload: TopicComposerSubmitPayload) => void | Promise<void>
  onArchiveTopic?: (topicId: string) => void | Promise<void>
  onOpenItem?: (itemUid: string) => void
  submitting?: boolean
  archiving?: boolean
  className?: string
}

type BadgeVariant = ComponentProps<typeof Badge>['variant']

const EVENT_KIND_META: Record<TopicEventKind, { label: string; variant: BadgeVariant }> = {
  note: { label: 'Note', variant: 'compactMuted' },
  artifact: { label: 'Artifact', variant: 'compactOutline' },
  question: { label: 'Question', variant: 'warning' },
  decision: { label: 'Decision', variant: 'success' },
  summary: { label: 'Summary', variant: 'secondary' }
}

const MONTH_SHORT_NAMES = [
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec'
] as const

function formatEventTimestamp(iso: string): string {
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) {
    return iso
  }
  const month = MONTH_SHORT_NAMES[parsed.getUTCMonth()] ?? ''
  const day = parsed.getUTCDate()
  const hours = String(parsed.getUTCHours()).padStart(2, '0')
  const minutes = String(parsed.getUTCMinutes()).padStart(2, '0')
  return `${month} ${day}, ${hours}:${minutes}`
}

function getParticipantLabel(
  participantId: string,
  memberById: ReadonlyMap<string, TopicMemberRecord>
): string {
  const member = memberById.get(participantId)
  const trimmedRole = member?.roleLabel?.trim()
  return trimmedRole && trimmedRole.length > 0 ? trimmedRole : participantId
}

function AuthorKindIcon({ kind }: { kind: TopicParticipantKind }): JSX.Element {
  if (kind === 'bot') {
    return <Bot className="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
  }
  if (kind === 'worker') {
    return <Cpu className="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
  }
  return <User className="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
}

export function TopicView({
  topic,
  members,
  events,
  onPostEvent,
  onArchiveTopic,
  onOpenItem,
  submitting = false,
  archiving = false,
  className
}: TopicViewProps): JSX.Element {
  const memberById = useMemo(() => {
    const map = new Map<string, TopicMemberRecord>()
    for (const member of members) {
      if (!map.has(member.participantId)) {
        map.set(member.participantId, member)
      }
    }
    return map
  }, [members])

  const isArchived = topic.status === 'archived'
  const itemUid = topic.itemUid

  return (
    <section
      data-slot="topic-view"
      data-status={topic.status}
      className={cn(
        'flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-background text-foreground',
        className
      )}
    >
      <header
        data-slot="topic-header"
        className="flex min-w-0 shrink-0 items-center justify-between gap-3 border-b border-border bg-background px-4 py-3"
      >
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <h2
            className="min-w-0 truncate text-sm font-semibold text-foreground"
            title={topic.title}
          >
            {topic.title}
          </h2>

          <Badge variant={isArchived ? 'compactMuted' : 'success'} className="shrink-0">
            {isArchived ? 'Archived' : 'Active'}
          </Badge>

          {itemUid ? (
            onOpenItem ? (
              <button
                type="button"
                onClick={() => onOpenItem(itemUid)}
                className="inline-flex max-w-44 min-w-0 shrink-0 cursor-pointer items-center gap-1 rounded-full border border-border bg-secondary/50 px-2 py-0.5 font-mono text-2xs text-muted-foreground transition-colors duration-150 hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none motion-reduce:transition-none"
                title={itemUid}
              >
                <Link2 className="size-3 shrink-0" aria-hidden="true" />
                <span className="truncate">{itemUid}</span>
              </button>
            ) : (
              <Badge variant="compactSubtle" className="max-w-44 min-w-0 shrink-0">
                <Link2 className="size-3 shrink-0" aria-hidden="true" />
                <span className="truncate font-mono" title={itemUid}>
                  {itemUid}
                </span>
              </Badge>
            )
          ) : null}
        </div>

        {!isArchived ? (
          <div className="flex shrink-0 items-center gap-1.5">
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
          </div>
        ) : null}
      </header>

      <TopicMemberBar members={members} />

      {topic.wakesPaused && !isArchived ? <TopicPausedNotice /> : null}

      <div
        data-slot="topic-event-stream"
        className="scrollbar-sleek min-h-0 flex-1 overflow-y-auto px-4 py-3"
      >
        {events.length === 0 ? (
          <div
            data-slot="topic-empty-state"
            className="flex h-full min-h-40 flex-col items-center justify-center gap-2 px-6 py-10 text-center"
          >
            <MessageSquare className="size-7 text-muted-foreground/50" aria-hidden="true" />
            <p className="text-sm font-medium text-foreground">No events yet</p>
            <p className="max-w-xs text-xs text-muted-foreground">
              {isArchived
                ? 'This topic was archived with no events.'
                : 'Post a note, question, decision, or artifact to start the thread.'}
            </p>
          </div>
        ) : (
          <ol className="flex min-w-0 flex-col gap-3">
            {events.map((event) => {
              const authorMember = memberById.get(event.authorId)
              const authorLabel = getParticipantLabel(event.authorId, memberById)
              const kindMeta = EVENT_KIND_META[event.kind]
              const hasRemoteAuthorHost =
                authorMember !== undefined && authorMember.hostId !== 'local'

              return (
                <li
                  key={event.id}
                  data-slot="topic-event-row"
                  data-kind={event.kind}
                  className="min-w-0 rounded-xl border border-border bg-card px-3.5 py-3 shadow-xs"
                >
                  <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-2 gap-y-1">
                    <div className="flex min-w-0 items-center gap-1.5">
                      <AuthorKindIcon kind={event.authorKind} />
                      <span
                        className="max-w-56 min-w-0 truncate text-xs font-medium text-foreground"
                        title={authorLabel}
                      >
                        {authorLabel}
                      </span>
                      {hasRemoteAuthorHost ? (
                        <Badge variant="hostContext" className="max-w-24 shrink-0">
                          <span className="truncate" title={authorMember.hostId}>
                            {authorMember.hostId}
                          </span>
                        </Badge>
                      ) : null}
                      <Badge variant={kindMeta.variant} className="shrink-0">
                        {kindMeta.label}
                      </Badge>
                    </div>

                    <div className="flex shrink-0 items-center gap-2 text-3xs text-muted-foreground">
                      <span className="font-mono tabular-nums">#{event.seq}</span>
                      <time dateTime={event.createdAt}>
                        {formatEventTimestamp(event.createdAt)}
                      </time>
                    </div>
                  </div>

                  <p className="mt-1.5 break-words [overflow-wrap:anywhere] text-sm font-medium text-foreground">
                    {event.digest}
                  </p>

                  {event.body.trim().length > 0 ? (
                    <p className="mt-1 whitespace-pre-wrap break-words [overflow-wrap:anywhere] text-xs leading-relaxed text-muted-foreground">
                      {event.body}
                    </p>
                  ) : null}

                  {event.mentions.length > 0 ? (
                    <div
                      data-slot="topic-event-mentions"
                      className="mt-2.5 flex min-w-0 flex-wrap items-center gap-1.5"
                    >
                      {event.mentions.map((mentionId) => {
                        const mentionLabel = getParticipantLabel(mentionId, memberById)
                        return (
                          <Badge key={mentionId} variant="promptPill" className="max-w-48 min-w-0">
                            <AtSign className="size-3 shrink-0" aria-hidden="true" />
                            <span className="truncate" title={mentionLabel}>
                              {mentionLabel}
                            </span>
                          </Badge>
                        )
                      })}
                    </div>
                  ) : null}

                  {event.artifacts.length > 0 ? (
                    <div
                      data-slot="topic-event-artifacts"
                      className="mt-2 flex min-w-0 flex-wrap items-center gap-1.5"
                    >
                      {event.artifacts.map((artifact) => (
                        <Badge key={artifact} variant="compactSubtle" className="max-w-64 min-w-0">
                          <Paperclip className="size-3 shrink-0" aria-hidden="true" />
                          <span className="truncate font-mono" title={artifact}>
                            {artifact}
                          </span>
                        </Badge>
                      ))}
                    </div>
                  ) : null}
                </li>
              )
            })}
          </ol>
        )}
      </div>

      {!isArchived ? (
        <TopicComposer members={members} onSubmit={onPostEvent} submitting={submitting} />
      ) : null}
    </section>
  )
}
