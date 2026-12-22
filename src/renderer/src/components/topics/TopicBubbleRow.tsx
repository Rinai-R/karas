import type { JSX } from 'react'
import { FileText, Zap } from 'lucide-react'
import { cn } from '@/lib/class-names'
import type {
  TopicEventKind,
  TopicEventRecord,
  TopicMemberRecord,
  TopicParticipantKind
} from '../../../../shared/topics/topic-schema'
import { participantAvatarTone, participantMonogram } from './topic-participant-utils'
import { TopicArchiveContent } from './TopicArchiveContent'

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

function formatTime(iso: string): string {
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) {
    return iso
  }
  const hours = String(parsed.getHours()).padStart(2, '0')
  const minutes = String(parsed.getMinutes()).padStart(2, '0')
  return `${MONTH_SHORT_NAMES[parsed.getMonth()] ?? ''} ${parsed.getDate()} ${hours}:${minutes}`
}

const KIND_BADGE: Partial<Record<TopicEventKind, { label: string; className: string }>> = {
  question: {
    label: 'Question',
    className: 'bg-status-warning-background text-status-warning-text'
  },
  decision: {
    label: 'Decision',
    className: 'bg-status-success-background text-status-success'
  },
  artifact: {
    label: 'Artifact',
    className: 'bg-ai-action-accent/15 text-ai-action-accent'
  },
  summary: {
    label: 'Summary',
    className: 'bg-agent-working/15 text-agent-working-text'
  }
}

export type TopicBubbleRowProps = {
  event: TopicEventRecord
  archiveMarkdown?: string
  memberById: ReadonlyMap<string, TopicMemberRecord>
  eventBySeq: ReadonlyMap<number, TopicEventRecord>
  resolveName: (participantId: string, kind: TopicParticipantKind) => string
  groupedWithPrev: boolean
}

/** One group-chat bubble: person on the right, agents on the left, with inline kind tag, quote, and artifact cards. */
export function TopicBubbleRow({
  event,
  archiveMarkdown,
  memberById,
  eventBySeq,
  resolveName,
  groupedWithPrev
}: TopicBubbleRowProps): JSX.Element {
  const isOwner = event.authorKind === 'human'
  const authorMember = memberById.get(event.authorId)
  const authorName = resolveName(event.authorId, event.authorKind)
  const remoteHost =
    authorMember && authorMember.hostId !== 'local' ? authorMember.hostId : undefined
  const kindBadge = KIND_BADGE[event.kind]
  const resolvedQuestion =
    event.resolvesSeq !== undefined ? eventBySeq.get(event.resolvesSeq) : undefined
  const trimmedBody = event.body.trim()
  const showBody = trimmedBody.length > 0 && trimmedBody !== event.digest.trim()
  const mentionLabels = event.mentions.map((id) => {
    const target = memberById.get(id)
    return resolveName(id, target?.participantKind ?? 'worker')
  })

  return (
    <li
      data-slot="topic-event-row"
      data-kind={event.kind}
      data-owner={isOwner ? 'true' : 'false'}
      className={cn('flex min-w-0 flex-col gap-1.5', groupedWithPrev ? 'mt-1' : 'mt-3 first:mt-0')}
    >
      <div
        className={cn(
          'flex min-w-0 items-start gap-2.5',
          isOwner ? 'ml-auto max-w-[80%] flex-row-reverse' : 'mr-auto max-w-[82%]'
        )}
      >
        {!isOwner ? (
          <span
            className={cn(
              'mt-5 inline-flex size-7 shrink-0 items-center justify-center rounded-lg border text-xs font-semibold',
              groupedWithPrev && 'invisible mt-0',
              participantAvatarTone(event.authorId, event.authorKind)
            )}
            aria-hidden="true"
          >
            {participantMonogram(authorName)}
          </span>
        ) : null}

        <div className={cn('flex min-w-0 flex-col gap-1', isOwner && 'items-end')}>
          {!groupedWithPrev ? (
            <div
              className={cn(
                'flex min-w-0 flex-wrap items-center gap-1.5 px-0.5 text-2xs text-muted-foreground',
                isOwner && 'justify-end'
              )}
            >
              {!isOwner ? (
                <span
                  className="max-w-52 truncate font-medium text-foreground/90"
                  title={authorName}
                >
                  {authorName}
                </span>
              ) : null}
              {remoteHost ? (
                <span className="max-w-28 truncate rounded-full bg-secondary px-1.5 py-px font-mono text-3xs text-muted-foreground">
                  {remoteHost}
                </span>
              ) : null}
              <time dateTime={event.createdAt} className="tabular-nums opacity-80">
                {formatTime(event.createdAt)}
              </time>
            </div>
          ) : null}

          <div
            className={cn(
              'min-w-0 border px-3.5 py-2.5 text-sm leading-5 break-words [overflow-wrap:anywhere]',
              isOwner
                ? 'rounded-2xl rounded-tr-sm border-chat-user-border bg-chat-user-surface text-foreground'
                : 'rounded-2xl rounded-tl-sm border-border bg-card text-foreground'
            )}
          >
            {resolvedQuestion ? (
              <div className="mb-1.5 border-l-2 border-status-warning/60 pl-2 text-2xs text-muted-foreground">
                <span className="font-medium">
                  {resolveName(resolvedQuestion.authorId, resolvedQuestion.authorKind)}:
                </span>{' '}
                <span>{resolvedQuestion.digest}</span>
              </div>
            ) : event.resolvesSeq !== undefined ? (
              <div className="mb-1.5 border-l-2 border-status-warning/60 pl-2 text-2xs text-muted-foreground">
                Settles #{event.resolvesSeq}
              </div>
            ) : null}

            <p className="leading-5">
              {kindBadge ? (
                <span
                  className={cn(
                    'mr-1.5 inline-flex items-center rounded-full px-2 py-px align-[1px] text-3xs font-semibold',
                    kindBadge.className
                  )}
                >
                  {kindBadge.label}
                </span>
              ) : null}
              {mentionLabels.length > 0 ? (
                <span className="mr-1.5 inline-flex flex-wrap gap-1 align-baseline">
                  {mentionLabels.map((label, index) => (
                    <span
                      key={`${event.mentions[index]}`}
                      className="font-medium text-agent-working-text"
                    >
                      @{label}
                    </span>
                  ))}
                </span>
              ) : null}
              <span>{event.digest}</span>
            </p>

            {archiveMarkdown ? (
              <TopicArchiveContent markdown={archiveMarkdown} />
            ) : showBody ? (
              <p className="mt-1 whitespace-pre-wrap text-xs leading-relaxed text-muted-foreground">
                {trimmedBody}
              </p>
            ) : null}

            {event.artifacts.length > 0 ? (
              <div data-slot="topic-event-artifacts" className="mt-2 flex flex-col gap-1.5">
                {event.artifacts.map((artifact) => (
                  <div
                    key={artifact}
                    className="flex min-w-0 items-center gap-2.5 rounded-lg border border-border bg-background/50 px-2.5 py-1.5"
                    title={artifact}
                  >
                    <span className="inline-flex size-7 shrink-0 items-center justify-center rounded-md bg-ai-action-accent/15 text-ai-action-accent">
                      <FileText className="size-3.5" aria-hidden="true" />
                    </span>
                    <div className="min-w-0 flex-1">
                      <p className="truncate font-mono text-xs text-foreground">
                        {artifact.split('/').at(-1) ?? artifact}
                      </p>
                      <p className="truncate font-mono text-3xs text-muted-foreground">
                        {artifact}
                      </p>
                    </div>
                  </div>
                ))}
              </div>
            ) : null}
          </div>
        </div>
      </div>

      {mentionLabels.length > 0 ? (
        <div
          data-slot="topic-event-mentions"
          className="mx-auto flex max-w-full min-w-0 items-center justify-center gap-1 px-2 text-center text-2xs text-muted-foreground/80"
        >
          <Zap className="size-3 shrink-0" aria-hidden="true" />
          <span className="min-w-0 break-words [overflow-wrap:anywhere]">
            {isOwner ? 'You' : authorName} mentioned{' '}
            <strong className="font-medium text-muted-foreground">
              {mentionLabels.join(', ')}
            </strong>
          </span>
        </div>
      ) : null}
    </li>
  )
}
