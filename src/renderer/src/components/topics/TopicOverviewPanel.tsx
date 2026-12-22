import { useMemo } from 'react'
import type { JSX } from 'react'
import { Bell, BellOff, Check, Copy, FileText, ShieldAlert, Zap } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { useTranslate } from '@/i18n/use-translate'
import { NativeChatPendingIcon } from '@/components/native-chat/queue/NativeChatPendingIcon'
import type { Bot } from '../../../../shared/bot-types'
import { cn } from '@/lib/class-names'
import type {
  TopicDigest,
  TopicEventRecord,
  TopicLinkedItem,
  TopicRecord,
  TopicMemberAsk,
  TopicMemberRecord,
  TopicOpenQuestion
} from '../../../../shared/topics/topic-schema'
import { participantAvatarTone, participantMonogram } from './topic-participant-utils'
import { TopicItemSection } from './TopicItemSection'
import type { TopicOverviewAction } from './topic-pane-data'

export type TopicOverviewPanelProps = {
  topic: TopicRecord
  item?: TopicLinkedItem
  owner?: Bot
  onAction?: (action: TopicOverviewAction) => void
  onOpenItem?: (itemUid: string) => void
  busy: boolean
  pendingAction: TopicOverviewAction | null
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

function ArchiveSummary({ markdown }: { markdown: string }): JSX.Element {
  const t = useTranslate()
  return (
    <section className="flex shrink-0 flex-col gap-1.5">
      <div className="flex flex-wrap items-center justify-between gap-1">
        <span className="text-2xs font-semibold tracking-wider text-muted-foreground uppercase">
          {t('topics.archive.title', 'Archive')}
        </span>
        <Button
          type="button"
          variant="ghost-inset"
          size="xs"
          onClick={() => {
            void window.api.ui.writeClipboardText(markdown).then(
              () => toast.success(t('topics.archive.copied', 'Markdown copied')),
              () => toast.error(t('topics.archive.copyFailed', 'Could not copy Markdown'))
            )
          }}
        >
          <Copy className="size-3.5" aria-hidden="true" />
          {t('topics.archive.copy', 'Copy Markdown')}
        </Button>
      </div>
      <pre
        data-slot="topic-archive-markdown"
        aria-label={t('topics.archive.preview', 'Archived Markdown')}
        tabIndex={0}
        className="scrollbar-sleek max-h-56 overflow-y-auto rounded-md border border-border bg-background p-2 font-mono text-2xs leading-relaxed whitespace-pre-wrap select-text [overflow-wrap:anywhere]"
      >
        {markdown}
      </pre>
    </section>
  )
}

export function TopicOverviewPanel({
  topic,
  item,
  owner,
  busy,
  pendingAction,
  onAction,
  onOpenItem,
  members,
  events,
  digest,
  resolveName,
  onReplyQuestion,
  onOpenMember,
  className
}: TopicOverviewPanelProps): JSX.Element {
  const t = useTranslate()
  const overview = useMemo(() => deriveOverview(events, digest), [events, digest])
  const visibleMembers = useMemo(
    () => members.filter((member) => member.participantKind !== 'human'),
    [members]
  )
  const latest = events.at(-1)
  const latestSeq = latest?.seq ?? 0
  const markdown =
    topic.status === 'archived' && latest?.kind === 'summary' ? latest.body : undefined

  return (
    <aside
      data-slot="topic-overview-panel"
      className={cn(
        'scrollbar-sleek flex h-full w-72 shrink-0 flex-col gap-4 overflow-y-auto border-l border-border bg-card/40 px-3.5 py-3 text-xs backdrop-blur-xl',
        className
      )}
    >
      {markdown ? <ArchiveSummary markdown={markdown} /> : null}
      <TopicItemSection
        owner={owner}
        itemUid={topic.itemUid}
        item={item}
        onAction={onAction}
        onOpenItem={onOpenItem}
        busy={busy}
        pending={pendingAction?.kind === 'item' ? pendingAction.action : undefined}
      />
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
          const muted = member.notificationMode === 'muted'
          const pending = member.pendingWake
          const editMember = member.wakeable ? onAction : undefined
          const updating =
            pendingAction &&
            'participantId' in pendingAction &&
            pendingAction.participantId === member.participantId
          const readStatus = !member.wakeable
            ? 'Read-only'
            : latestSeq > 0 && member.lastReadSeq >= latestSeq
              ? 'Caught up'
              : member.lastReadSeq > 0
                ? `Read to #${member.lastReadSeq}`
                : 'Not read yet'

          return (
            <div
              key={`${member.hostId}:${member.participantId}`}
              data-slot="topic-member"
              data-participant-id={member.participantId}
              className="flex flex-col"
            >
              <div className="flex min-w-0 items-center gap-1">
                <button
                  type="button"
                  disabled={!canOpen}
                  onClick={() => onOpenMember?.(member)}
                  className={cn(
                    'flex min-w-0 flex-1 items-center gap-2.5 rounded-lg px-1.5 py-1.5 text-left transition-colors',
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
                    <NativeChatPendingIcon pending={!!updating} className="size-3.5">
                      {participantMonogram(name)}
                    </NativeChatPendingIcon>
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="truncate font-medium text-foreground">{name}</p>
                    {!isLocal ? (
                      <p
                        className="truncate font-mono text-3xs text-muted-foreground"
                        title={member.hostId}
                      >
                        {member.hostId}
                      </p>
                    ) : null}
                    <p className="truncate text-2xs text-muted-foreground">
                      {muted ? `${t('topics.muted', 'Muted')} · ` : ''}
                      {readStatus}
                    </p>
                  </div>
                </button>
                {editMember ? (
                  <Button
                    type="button"
                    size="xs"
                    variant="ghost-muted"
                    aria-label={
                      muted
                        ? t('topics.unmuteMember', 'Unmute {{name}}', { name })
                        : t('topics.muteMember', 'Mute {{name}}', { name })
                    }
                    disabled={busy}
                    onClick={() =>
                      editMember({
                        kind: 'notifications',
                        participantId: member.participantId,
                        notificationMode: muted ? 'mentions' : 'muted'
                      })
                    }
                  >
                    {muted ? (
                      <Bell className="size-3.5" aria-hidden="true" />
                    ) : (
                      <BellOff className="size-3.5" aria-hidden="true" />
                    )}
                    {muted ? t('topics.unmute', 'Unmute') : t('topics.mute', 'Mute')}
                  </Button>
                ) : null}
              </div>
              {pending ? (
                <div className="flex flex-wrap items-center justify-between gap-1 pl-10 text-2xs">
                  <span className="text-status-warning-text">
                    {pending.reason === 'offline'
                      ? t('topics.pendingOffline', 'Offline · Wake pending for #{{seq}}', {
                          seq: pending.seq
                        })
                      : t('topics.pendingUnreachable', 'Unreachable · Wake pending for #{{seq}}', {
                          seq: pending.seq
                        })}
                  </span>
                  {editMember ? (
                    <Button
                      type="button"
                      size="xs"
                      variant="outline"
                      disabled={busy || muted || topic.wakesPaused}
                      aria-label={t('topics.retryWake', 'Retry wake for {{name}}', { name })}
                      onClick={() =>
                        editMember({ kind: 'retry', participantId: member.participantId })
                      }
                    >
                      {t('common.retry', 'Retry')}
                    </Button>
                  ) : null}
                </div>
              ) : null}
            </div>
          )
        })}
      </section>
    </aside>
  )
}
