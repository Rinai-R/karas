import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { JSX } from 'react'
import { Archive, Link2, Lock, MessageSquare, PanelRight, Zap } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import {
  TOPIC_OWNER_PARTICIPANT_ID,
  TOPIC_WAKE_BUDGET,
  type TopicDigest,
  type TopicEventRecord,
  type TopicMemberRecord,
  type TopicOpenQuestion,
  type TopicParticipantKind,
  type TopicRecord
} from '../../../../shared/topics/topic-schema'
import type { Bot } from '../../../../shared/bot-types'
import { TopicBubbleRow } from './TopicBubbleRow'
import { TopicComposer, type TopicComposerSubmitPayload } from './TopicComposer'
import { TopicOverviewPanel } from './TopicOverviewPanel'
import { TopicPausedNotice } from './TopicPausedNotice'
import {
  participantAvatarTone,
  participantMonogram,
  resolveTopicParticipantName
} from './topic-participant-utils'

const EMPTY_BOTS: readonly Bot[] = []

export type TopicViewProps = {
  topic: TopicRecord
  members: readonly TopicMemberRecord[]
  events: readonly TopicEventRecord[]
  digest?: TopicDigest | null
  bots?: readonly Bot[]
  onPostEvent?: (payload: TopicComposerSubmitPayload) => void | Promise<void>
  onArchiveTopic?: (topicId: string) => void | Promise<void>
  onOpenItem?: (itemUid: string) => void
  onOpenMember?: (member: TopicMemberRecord) => void
  submitting?: boolean
  archiving?: boolean
  className?: string
}

/** Group-chat bubble Topic view: header with wake-budget pill, pinned open question, bubble stream, glass composer, and collapsible overview index. */
export function TopicView({
  topic,
  members,
  events,
  digest = null,
  bots = EMPTY_BOTS,
  onPostEvent,
  onArchiveTopic,
  onOpenItem,
  onOpenMember,
  submitting = false,
  archiving = false,
  className
}: TopicViewProps): JSX.Element {
  const [overviewOpen, setOverviewOpen] = useState(true)
  const [resolvingQuestion, setResolvingQuestion] = useState<TopicOpenQuestion | null>(null)
  const streamRef = useRef<HTMLDivElement>(null)

  const memberById = useMemo(() => {
    const map = new Map<string, TopicMemberRecord>()
    for (const member of members) {
      if (!map.has(member.participantId)) {
        map.set(member.participantId, member)
      }
    }
    return map
  }, [members])

  const botsById = useMemo(() => {
    const map = new Map<string, Bot>()
    for (const bot of bots) {
      if (!map.has(bot.id)) {
        map.set(bot.id, bot)
      }
    }
    return map
  }, [bots])

  const eventBySeq = useMemo(() => {
    const map = new Map<number, TopicEventRecord>()
    for (const event of events) {
      map.set(event.seq, event)
    }
    return map
  }, [events])

  const resolveName = useCallback(
    (participantId: string, kind: TopicParticipantKind) =>
      resolveTopicParticipantName(participantId, kind, memberById, botsById),
    [memberById, botsById]
  )

  const resolveMemberName = useCallback(
    (member: TopicMemberRecord) => resolveName(member.participantId, member.participantKind),
    [resolveName]
  )

  const openQuestions = useMemo<readonly TopicOpenQuestion[]>(() => {
    if (digest) {
      return digest.openQuestions
    }
    const settled = new Set(
      events.flatMap((event) => (event.resolvesSeq !== undefined ? [event.resolvesSeq] : []))
    )
    return events
      .filter((event) => event.kind === 'question' && !settled.has(event.seq))
      .map((event) => ({
        seq: event.seq,
        authorId: event.authorId,
        digest: event.digest,
        asksYou: event.mentions.includes(TOPIC_OWNER_PARTICIPANT_ID)
      }))
  }, [digest, events])

  const latestSeq = events.at(-1)?.seq ?? 0
  useEffect(() => {
    const el = streamRef.current
    if (!el) {
      return
    }
    el.scrollTop = el.scrollHeight
  }, [topic.id, latestSeq])

  const isArchived = topic.status === 'archived'
  const itemUid = topic.itemUid
  const ownerBotName = resolveName(topic.ownerBotId, 'bot')
  const nonHumanMembers = useMemo(
    () => members.filter((member) => member.participantKind !== 'human'),
    [members]
  )
  const hostCount = useMemo(
    () => new Set(nonHumanMembers.map((member) => member.hostId)).size,
    [nonHumanMembers]
  )
  const topQuestion = !isArchived ? (openQuestions[0] ?? null) : null
  const wakeRatio = Math.min(100, Math.round((topic.wakesSpent / TOPIC_WAKE_BUDGET) * 100))

  return (
    <section
      data-slot="topic-view"
      data-status={topic.status}
      className={cn(
        '@container flex h-full min-h-0 min-w-0 overflow-hidden bg-background text-foreground',
        className
      )}
    >
      <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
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
                      title={itemUid}
                    >
                      <Link2 className="size-3 shrink-0" aria-hidden="true" />
                      <span className="truncate">{itemUid}</span>
                    </button>
                  ) : (
                    <span
                      className="hidden max-w-36 min-w-0 items-center gap-1 font-mono text-2xs @xl:inline-flex"
                      title={itemUid}
                    >
                      <Link2 className="size-3 shrink-0" aria-hidden="true" />
                      <span className="truncate">{itemUid}</span>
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
              aria-label={overviewOpen ? 'Hide overview panel' : 'Show overview panel'}
              aria-pressed={overviewOpen}
              onClick={() => setOverviewOpen((open) => !open)}
            >
              <PanelRight className="size-4" aria-hidden="true" />
            </Button>
          </div>
        </header>

        {topQuestion ? (
          <div className="shrink-0 border-b border-border/60 bg-background px-5 py-2">
            <div
              data-slot="topic-pinned-question"
              className="flex items-center gap-2.5 rounded-xl border border-status-warning-border bg-status-warning-background px-3 py-1.5 text-xs"
            >
              <span className="inline-flex shrink-0 items-center gap-1 font-semibold text-status-warning-text">
                <Zap className="size-3.5" aria-hidden="true" />
                <span>Open {openQuestions.length}</span>
              </span>
              <span className="min-w-0 flex-1 truncate text-foreground" title={topQuestion.digest}>
                {topQuestion.digest}
              </span>
              {topQuestion.asksYou ? (
                <span className="shrink-0 rounded-full bg-agent-working/15 px-2 py-px text-3xs font-medium text-agent-working-text">
                  Asks you
                </span>
              ) : null}
              <Button
                type="button"
                variant="outline"
                size="xs"
                onClick={() => setResolvingQuestion(topQuestion)}
              >
                Decide
              </Button>
            </div>
          </div>
        ) : null}

        {topic.wakesPaused && !isArchived ? <TopicPausedNotice /> : null}

        <div
          ref={streamRef}
          data-slot="topic-event-stream"
          className="scrollbar-sleek min-h-0 flex-1 overflow-y-auto px-5 py-4"
        >
          {events.length === 0 ? (
            <div
              data-slot="topic-empty-state"
              className="flex h-full min-h-40 flex-col items-center justify-center gap-2 px-6 py-10 text-center"
            >
              <MessageSquare className="size-7 text-muted-foreground/50" aria-hidden="true" />
              <p className="text-sm font-medium text-foreground">No posts yet</p>
              <p className="max-w-xs text-xs text-muted-foreground">
                {isArchived
                  ? 'This topic was archived with no posts.'
                  : 'Share conclusions, open questions, decisions, or artifacts here. @mention a member to wake it.'}
              </p>
            </div>
          ) : (
            <ol className="mx-auto flex w-full max-w-3xl min-w-0 flex-col">
              {events.map((event, index) => {
                const prev = index > 0 ? events[index - 1] : undefined
                const groupedWithPrev =
                  prev !== undefined &&
                  prev.authorId === event.authorId &&
                  prev.authorKind === event.authorKind &&
                  prev.mentions.length === 0
                return (
                  <TopicBubbleRow
                    key={event.id}
                    event={event}
                    memberById={memberById}
                    eventBySeq={eventBySeq}
                    resolveName={resolveName}
                    groupedWithPrev={groupedWithPrev}
                  />
                )
              })}
            </ol>
          )}
        </div>

        {isArchived ? (
          <div className="mx-auto w-full max-w-3xl shrink-0 px-5 pt-1 pb-3.5">
            <div className="flex items-center gap-2 rounded-xl border border-dashed border-border px-3.5 py-2.5 text-xs text-muted-foreground">
              <Lock className="size-3.5 shrink-0" aria-hidden="true" />
              <span>Archived and read-only. Members can still read past posts on demand.</span>
            </div>
          </div>
        ) : (
          <TopicComposer
            members={members}
            resolveName={resolveMemberName}
            resolvingQuestion={resolvingQuestion}
            onClearResolvingQuestion={() => setResolvingQuestion(null)}
            wakesPaused={topic.wakesPaused}
            onSubmit={onPostEvent}
            submitting={submitting}
          />
        )}
      </div>

      {overviewOpen ? (
        <TopicOverviewPanel
          members={members}
          events={events}
          digest={digest}
          resolveName={resolveName}
          onReplyQuestion={!isArchived ? (q) => setResolvingQuestion(q) : undefined}
          onOpenMember={onOpenMember}
          className="hidden @3xl:flex"
        />
      ) : null}
    </section>
  )
}
