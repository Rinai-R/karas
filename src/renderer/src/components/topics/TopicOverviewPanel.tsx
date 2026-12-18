import { useMemo } from 'react'
import type { JSX } from 'react'
import { Check, ChevronRight, FileText, ShieldAlert, Zap } from 'lucide-react'
import { cn } from '@/lib/class-names'
import type {
  TopicDigest,
  TopicEventRecord,
  TopicMemberAsk,
  TopicMemberRecord,
  TopicOpenQuestion
} from '../../../../shared/topics/topic-schema'
import { participantAvatarTone, participantMonogram } from './topic-participant-utils'

export type TopicOverviewPanelProps = {
  members: readonly TopicMemberRecord[]
  events: readonly TopicEventRecord[]
  digest?: TopicDigest | null
  resolveName: (participantId: string, kind: TopicMemberRecord['participantKind']) => string
  onReplyQuestion?: (question: TopicOpenQuestion) => void
  onOpenMember?: (member: TopicMemberRecord) => void
  className?: string
}

type DerivedOverview = {
  openQuestions: readonly TopicOpenQuestion[]
  decisions: readonly { seq: number; digest: string; resolvesSeq?: number }[]
  artifacts: readonly { seq: number; authorId: string; path: string }[]
  waitingOnYou: readonly TopicMemberAsk[]
}

function deriveOverview(
  events: readonly TopicEventRecord[],
  digest: TopicDigest | null | undefined
): DerivedOverview {
  if (digest) {
    return {
      openQuestions: digest.openQuestions,
      decisions: digest.decisions,
      artifacts: digest.artifacts,
      waitingOnYou: digest.waitingOnYou
    }
  }
  const settled = new Set(
    events.flatMap((event) => (event.resolvesSeq !== undefined ? [event.resolvesSeq] : []))
  )
  const openQuestions: TopicOpenQuestion[] = events
    .filter((event) => event.kind === 'question' && !settled.has(event.seq))
    .map((event) => ({
      seq: event.seq,
      authorId: event.authorId,
      digest: event.digest,
      asksYou: event.mentions.includes('human:owner')
    }))
  const decisions = events
    .filter((event) => event.kind === 'decision')
    .map((event) => ({
      seq: event.seq,
      digest: event.digest,
      ...(event.resolvesSeq !== undefined ? { resolvesSeq: event.resolvesSeq } : {})
    }))
  const artifacts = events
    .filter((event) => event.kind === 'artifact' || event.artifacts.length > 0)
    .flatMap((event) =>
      event.artifacts.map((path) => ({ seq: event.seq, authorId: event.authorId, path }))
    )
  return { openQuestions, decisions, artifacts, waitingOnYou: [] }
}

/** Right-side Topic index: open questions, decisions, live member asks, artifacts, and members. */
export function TopicOverviewPanel({
  members,
  events,
  digest,
  resolveName,
  onReplyQuestion,
  onOpenMember,
  className
}: TopicOverviewPanelProps): JSX.Element {
  const overview = useMemo(() => deriveOverview(events, digest), [events, digest])
  const visibleMembers = useMemo(
    () => members.filter((member) => member.participantKind !== 'human'),
    [members]
  )
  const latestSeq = events.at(-1)?.seq ?? 0

  return (
    <aside
      data-slot="topic-overview-panel"
      className={cn(
        'scrollbar-sleek flex h-full w-72 shrink-0 flex-col gap-4 overflow-y-auto border-l border-border bg-card/40 px-3.5 py-3 text-xs backdrop-blur-xl',
        className
      )}
    >
      <section className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between text-2xs font-semibold tracking-wider text-muted-foreground uppercase">
          <span>Open questions</span>
          <span className="tabular-nums">{overview.openQuestions.length}</span>
        </div>
        {overview.openQuestions.length === 0 ? (
          <p className="text-2xs text-muted-foreground/75">No open questions</p>
        ) : (
          overview.openQuestions.map((question) => (
            <button
              key={question.seq}
              type="button"
              disabled={!onReplyQuestion}
              onClick={() => onReplyQuestion?.(question)}
              className="flex items-start gap-2 rounded-lg border border-status-warning-border bg-status-warning-background px-2.5 py-2 text-left transition-colors hover:bg-accent/50 disabled:cursor-default"
            >
              <Zap className="mt-0.5 size-3 shrink-0 text-status-warning" aria-hidden="true" />
              <div className="min-w-0 flex-1">
                <p className="line-clamp-2 text-xs text-foreground">{question.digest}</p>
                <p className="mt-0.5 text-3xs text-muted-foreground">
                  #{question.seq}
                  {question.asksYou ? ' · asks you' : ''}
                </p>
              </div>
            </button>
          ))
        )}
      </section>

      {overview.waitingOnYou.length > 0 ? (
        <section className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between text-2xs font-semibold tracking-wider text-muted-foreground uppercase">
            <span>Waiting on you</span>
            <span className="tabular-nums">{overview.waitingOnYou.length}</span>
          </div>
          {overview.waitingOnYou.map((ask) => {
            const member = members.find((m) => m.participantId === ask.participantId)
            const name = member
              ? resolveName(member.participantId, member.participantKind)
              : ask.participantId
            return (
              <button
                key={`${ask.participantId}:${ask.kind}:${ask.title}`}
                type="button"
                disabled={!member || !onOpenMember}
                onClick={() => member && onOpenMember?.(member)}
                className="flex items-start gap-2 rounded-lg border border-agent-question/35 bg-agent-question/12 px-2.5 py-2 text-left transition-colors hover:bg-agent-question/20 disabled:cursor-default"
              >
                <ShieldAlert
                  className="mt-0.5 size-3.5 shrink-0 text-agent-question-text"
                  aria-hidden="true"
                />
                <div className="min-w-0 flex-1">
                  <p className="truncate font-medium text-foreground">
                    {name} · {ask.kind === 'permission' ? 'approval' : 'question'}
                  </p>
                  {ask.title ? (
                    <p className="mt-0.5 line-clamp-2 font-mono text-3xs text-muted-foreground">
                      {ask.title}
                    </p>
                  ) : null}
                </div>
              </button>
            )
          })}
        </section>
      ) : null}

      <section className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between text-2xs font-semibold tracking-wider text-muted-foreground uppercase">
          <span>Decisions</span>
          <span className="tabular-nums">{overview.decisions.length}</span>
        </div>
        {overview.decisions.length === 0 ? (
          <p className="text-2xs text-muted-foreground/75">None yet</p>
        ) : (
          overview.decisions.slice(-6).map((decision) => (
            <div
              key={decision.seq}
              className="flex items-start gap-2 rounded-lg px-1.5 py-1 text-xs text-foreground/90"
            >
              <Check className="mt-0.5 size-3 shrink-0 text-status-success" aria-hidden="true" />
              <span className="min-w-0 flex-1 break-words">{decision.digest}</span>
            </div>
          ))
        )}
      </section>

      <section className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between text-2xs font-semibold tracking-wider text-muted-foreground uppercase">
          <span>Artifacts</span>
          <span className="tabular-nums">{overview.artifacts.length}</span>
        </div>
        {overview.artifacts.length === 0 ? (
          <p className="text-2xs text-muted-foreground/75">None yet</p>
        ) : (
          overview.artifacts.map((artifact) => (
            <div
              key={`${artifact.seq}:${artifact.path}`}
              className="flex items-center gap-2 rounded-lg px-1.5 py-1"
              title={artifact.path}
            >
              <FileText className="size-3.5 shrink-0 text-ai-action-accent" aria-hidden="true" />
              <span className="min-w-0 flex-1 truncate font-mono text-2xs text-foreground/90">
                {artifact.path.split('/').at(-1) ?? artifact.path}
              </span>
            </div>
          ))
        )}
      </section>

      <section className="flex flex-col gap-1">
        <div className="flex items-center justify-between text-2xs font-semibold tracking-wider text-muted-foreground uppercase">
          <span>Members</span>
          <span className="tabular-nums">{visibleMembers.length}</span>
        </div>
        {visibleMembers.map((member) => {
          const name = resolveName(member.participantId, member.participantKind)
          const isLocal = member.hostId === 'local'
          const canOpen = Boolean(onOpenMember && isLocal)
          const readStatus = !member.wakeable
            ? 'Read-only'
            : latestSeq > 0 && member.lastReadSeq >= latestSeq
              ? 'Caught up'
              : member.lastReadSeq > 0
                ? `Read to #${member.lastReadSeq}`
                : 'Not read yet'

          return (
            <button
              key={`${member.hostId}:${member.participantId}`}
              type="button"
              disabled={!canOpen}
              onClick={() => onOpenMember?.(member)}
              className={cn(
                'flex items-center gap-2.5 rounded-lg px-1.5 py-1.5 text-left transition-colors',
                canOpen ? 'cursor-pointer hover:bg-accent/60' : 'cursor-default opacity-85'
              )}
              title={canOpen ? `Open ${name}'s session` : `${name} (${member.hostId})`}
            >
              <span
                className={cn(
                  'inline-flex size-6 shrink-0 items-center justify-center rounded-md border text-2xs font-semibold',
                  participantAvatarTone(member.participantId, member.participantKind)
                )}
              >
                {participantMonogram(name)}
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <span className="truncate font-medium text-foreground">{name}</span>
                  {!isLocal ? (
                    <span className="max-w-20 shrink-0 truncate rounded-full bg-secondary px-1.5 py-px font-mono text-3xs text-muted-foreground">
                      {member.hostId}
                    </span>
                  ) : null}
                </div>
                <p className="truncate text-3xs text-muted-foreground">{readStatus}</p>
              </div>
              {canOpen ? (
                <ChevronRight
                  className="size-3.5 shrink-0 text-muted-foreground"
                  aria-hidden="true"
                />
              ) : null}
            </button>
          )
        })}
      </section>
    </aside>
  )
}
