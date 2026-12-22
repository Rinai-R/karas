import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { JSX } from 'react'
import { Lock, MessageSquare, Zap } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import {
  TOPIC_OWNER_PARTICIPANT_ID,
  type TopicDigest,
  type TopicEventRecord,
  type TopicLinkedItem,
  type TopicMemberRecord,
  type TopicOpenQuestion,
  type TopicParticipantKind,
  type TopicRecord
} from '../../../../shared/topics/topic-schema'
import type { Bot } from '../../../../shared/bot-types'
import { topicArchiveForReader } from '../../../../shared/topics/topic-archive-markdown'
import { TopicBubbleRow } from './TopicBubbleRow'
import { TopicComposer, type TopicComposerSubmitPayload } from './TopicComposer'
import { TopicHeader } from './TopicHeader'
import { TopicOverviewPanel } from './TopicOverviewPanel'
import type { TopicOverviewAction } from './topic-pane-data'
import { TopicPausedNotice } from './TopicPausedNotice'
import { resolveTopicParticipantName } from './topic-participant-utils'
import { useTopicNarrowPane } from './use-topic-narrow-pane'

const EMPTY_BOTS: readonly Bot[] = []

export type TopicViewProps = {
  topic: TopicRecord
  members: readonly TopicMemberRecord[]
  events: readonly TopicEventRecord[]
  digest?: TopicDigest | null
  bots?: readonly Bot[]
  onPostEvent?: (payload: TopicComposerSubmitPayload) => boolean | void | Promise<boolean | void>
  onArchiveTopic?: (topicId: string) => void | Promise<void>
  onOpenItem?: (itemUid: string) => void
  item?: TopicLinkedItem
  onOverviewAction?: (action: TopicOverviewAction) => void
  pendingAction?: TopicOverviewAction | null
  onOpenMember?: (member: TopicMemberRecord, displayName: string) => void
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
  item,
  onOverviewAction,
  pendingAction = null,
  onOpenMember,
  submitting = false,
  archiving = false,
  className
}: TopicViewProps): JSX.Element {
  const sectionRef = useRef<HTMLElement>(null)
  const isNarrow = useTopicNarrowPane(sectionRef)
  const [wideOverviewOpen, setWideOverviewOpen] = useState(true)
  const [narrowDrawerOpen, setNarrowDrawerOpen] = useState(false)
  const overviewVisible = isNarrow ? narrowDrawerOpen : wideOverviewOpen
  const [resolvingQuestion, setResolvingQuestion] = useState<TopicOpenQuestion | null>(null)
  const streamRef = useRef<HTMLDivElement>(null)
  const stickToBottomRef = useRef(true)
  const prevTopicIdRef = useRef<string | null>(null)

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

  const latestEvent = events.at(-1)
  const latestSeq = latestEvent?.seq ?? 0
  const latestIsOwner = latestEvent?.authorKind === 'human'
  useEffect(() => {
    const el = streamRef.current
    if (!el) {
      return
    }
    const isInitialForTopic = prevTopicIdRef.current !== topic.id
    prevTopicIdRef.current = topic.id
    if (isInitialForTopic || stickToBottomRef.current || latestIsOwner) {
      el.scrollTop = el.scrollHeight
      stickToBottomRef.current = true
    }
  }, [topic.id, latestSeq, latestIsOwner])

  const handleStreamScroll = useCallback(() => {
    const el = streamRef.current
    if (!el) {
      return
    }
    stickToBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight <= 48
  }, [])

  const toggleOverview = useCallback(() => {
    if (isNarrow) {
      setNarrowDrawerOpen((open) => !open)
    } else {
      setWideOverviewOpen((open) => !open)
    }
  }, [isNarrow])

  const isArchived = topic.status === 'archived'
  const archiveMarkdown = useMemo(
    () =>
      isArchived && latestEvent?.kind === 'summary'
        ? topicArchiveForReader(latestEvent.body, members.map(resolveMemberName))
        : undefined,
    [isArchived, latestEvent, members, resolveMemberName]
  )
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
  const busy = submitting || archiving || !!pendingAction
  const overview = overviewVisible ? (
    <TopicOverviewPanel
      topic={topic}
      item={item}
      owner={botsById.get(topic.ownerBotId)}
      members={members}
      events={events}
      archiveMarkdown={archiveMarkdown}
      digest={digest}
      resolveName={resolveName}
      busy={busy}
      pendingAction={pendingAction}
      onAction={isArchived ? undefined : onOverviewAction}
      onReplyQuestion={
        isArchived
          ? undefined
          : (question) => {
              setResolvingQuestion(question)
              setNarrowDrawerOpen(false)
            }
      }
      onOpenMember={
        onOpenMember &&
        ((member) => {
          setNarrowDrawerOpen(false)
          onOpenMember(member, resolveMemberName(member))
        })
      }
      onOpenItem={
        onOpenItem &&
        ((uid) => {
          setNarrowDrawerOpen(false)
          onOpenItem(uid)
        })
      }
      className={isNarrow ? 'max-w-full bg-background/95 shadow-floating' : undefined}
    />
  ) : null

  return (
    <section
      ref={sectionRef}
      data-slot="topic-view"
      data-status={topic.status}
      className={cn(
        '@container relative flex h-full min-h-0 min-w-0 overflow-hidden bg-background text-foreground',
        className
      )}
    >
      <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        <TopicHeader
          topic={topic}
          ownerBotName={ownerBotName}
          nonHumanMembers={nonHumanMembers}
          hostCount={hostCount}
          resolveMemberName={resolveMemberName}
          archiving={archiving}
          overviewVisible={overviewVisible}
          onToggleOverview={toggleOverview}
          onArchiveTopic={busy ? undefined : onArchiveTopic}
          item={item}
          onOpenItem={item ? onOpenItem : undefined}
        />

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
          onScroll={handleStreamScroll}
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
                  : 'Share conclusions, open questions, decisions, or artifacts here. Use @ to mention a member.'}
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
                    archiveMarkdown={event === latestEvent ? archiveMarkdown : undefined}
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
            disabled={busy}
          />
        )}
      </div>

      {overview && isNarrow ? (
        <div
          data-slot="topic-overview-drawer"
          className="absolute inset-0 z-30 flex justify-end bg-background/55 backdrop-blur-xs"
          onClick={(event) => {
            if (event.target === event.currentTarget) {
              setNarrowDrawerOpen(false)
            }
          }}
        >
          {overview}
        </div>
      ) : (
        overview
      )}
    </section>
  )
}
