import { useMemo, useRef, useState } from 'react'
import type { JSX, KeyboardEvent } from 'react'
import { ArrowUp, AtSign, BellOff, Loader2, X, Zap } from 'lucide-react'
import { cn } from '@/lib/class-names'
import type {
  TopicEventKind,
  TopicMemberRecord,
  TopicOpenQuestion
} from '../../../../shared/topics/topic-schema'

export type TopicComposerSubmitPayload = {
  kind: TopicEventKind
  digest: string
  body: string
  mentions: string[]
  resolvesSeq?: number
}

export type TopicComposerProps = {
  members: readonly TopicMemberRecord[]
  resolveName: (member: TopicMemberRecord) => string
  onSubmit?: (payload: TopicComposerSubmitPayload) => void | Promise<void>
  resolvingQuestion?: TopicOpenQuestion | null
  onClearResolvingQuestion?: () => void
  disabled?: boolean
  submitting?: boolean
  wakesPaused?: boolean
  placeholder?: string
  className?: string
}

type ComposerKindChoice = {
  value: TopicEventKind
  label: string
}

const COMPOSER_KIND_CHOICES: readonly ComposerKindChoice[] = [
  { value: 'note', label: 'Message' },
  { value: 'question', label: 'Question' },
  { value: 'decision', label: 'Decision' },
  { value: 'artifact', label: 'Artifact' }
]

function deriveDigestFromText(text: string): string {
  const firstLine =
    text
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0) ?? ''
  if (firstLine.length <= 120) {
    return firstLine
  }
  return `${firstLine.slice(0, 119).trimEnd()}…`
}

function splitDigestAndBody(text: string): { digest: string; body: string } {
  const lines = text.split(/\r?\n/)
  const firstIdx = lines.findIndex((line) => line.trim().length > 0)
  if (firstIdx === -1) {
    return { digest: '', body: '' }
  }
  const firstLine = lines[firstIdx]!.trim()
  const rest = lines
    .slice(firstIdx + 1)
    .join('\n')
    .trim()
  if (firstLine.length <= 120) {
    return { digest: firstLine, body: rest }
  }
  return { digest: deriveDigestFromText(firstLine), body: text.trim() }
}

/** Group-chat bubble composer: single glass input, @-mention popover, compact kind selector and live wake hint. */
export function TopicComposer({
  members,
  resolveName,
  onSubmit,
  resolvingQuestion = null,
  onClearResolvingQuestion,
  disabled = false,
  submitting = false,
  wakesPaused = false,
  placeholder,
  className
}: TopicComposerProps): JSX.Element {
  const [kind, setKind] = useState<TopicEventKind>('note')
  const [text, setText] = useState('')
  const [selectedMentions, setSelectedMentions] = useState<string[]>([])
  const [mentionPickerOpen, setMentionPickerOpen] = useState(false)
  const textareaRef = useRef<HTMLTextAreaElement>(null)

  const effectiveKind: TopicEventKind = resolvingQuestion ? 'decision' : kind
  const nonHumanMembers = useMemo(
    () => members.filter((member) => member.participantKind !== 'human'),
    [members]
  )
  const wakeableIdSet = useMemo(
    () => new Set(nonHumanMembers.filter((m) => m.wakeable).map((m) => m.participantId)),
    [nonHumanMembers]
  )
  const activeMentions = useMemo(
    () => selectedMentions.filter((id) => wakeableIdSet.has(id)),
    [selectedMentions, wakeableIdSet]
  )

  const isDisabled = disabled || submitting
  const trimmed = text.trim()
  const canSubmit = !isDisabled && trimmed.length > 0

  const toggleMention = (member: TopicMemberRecord): void => {
    if (isDisabled || !member.wakeable) {
      return
    }
    setSelectedMentions((prev) =>
      prev.includes(member.participantId)
        ? prev.filter((id) => id !== member.participantId)
        : [...prev, member.participantId]
    )
    setMentionPickerOpen(false)
    textareaRef.current?.focus()
  }

  const handleSubmit = (): void => {
    if (!canSubmit) {
      return
    }
    const { digest, body } = splitDigestAndBody(trimmed)
    if (!digest) {
      return
    }
    const payload: TopicComposerSubmitPayload = {
      kind: effectiveKind,
      digest,
      body,
      mentions: activeMentions,
      ...(resolvingQuestion ? { resolvesSeq: resolvingQuestion.seq } : {})
    }
    setText('')
    setSelectedMentions([])
    setMentionPickerOpen(false)
    if (resolvingQuestion) {
      onClearResolvingQuestion?.()
    }
    void onSubmit?.(payload)
  }

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>): void => {
    if (event.key === 'Escape' && mentionPickerOpen) {
      event.preventDefault()
      setMentionPickerOpen(false)
      return
    }
    if (event.key === '@' && !event.metaKey && !event.ctrlKey && !event.altKey) {
      setMentionPickerOpen(true)
    }
    if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault()
      handleSubmit()
    }
  }

  const wakeNames = useMemo(() => {
    const byId = new Map(nonHumanMembers.map((m) => [m.participantId, resolveName(m)]))
    return activeMentions.map((id) => byId.get(id) ?? id)
  }, [activeMentions, nonHumanMembers, resolveName])

  const effectivePlaceholder =
    placeholder ??
    (wakesPaused
      ? 'Post a message to resume wakes…'
      : 'Write a message… @mention someone to wake them')

  return (
    <div
      data-slot="topic-composer"
      className={cn('relative mx-auto w-full max-w-3xl shrink-0 px-5 pt-1.5 pb-3.5', className)}
    >
      {mentionPickerOpen && nonHumanMembers.length > 0 ? (
        <div
          data-slot="topic-mention-popover"
          role="listbox"
          aria-label="Mention a topic member"
          className="absolute right-5 bottom-full left-5 z-20 mb-1.5 max-w-sm rounded-xl border border-border bg-popover/95 p-1.5 shadow-floating backdrop-blur-xl"
        >
          <div className="flex items-center justify-between px-2 py-1 text-2xs font-medium text-muted-foreground">
            <span>Mentioning a member wakes it</span>
            <button
              type="button"
              onClick={() => setMentionPickerOpen(false)}
              className="rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-foreground"
              aria-label="Close mention picker"
            >
              <X className="size-3" />
            </button>
          </div>
          <div className="flex max-h-52 flex-col gap-0.5 overflow-y-auto scrollbar-sleek">
            {nonHumanMembers.map((member) => {
              const name = resolveName(member)
              const selected = activeMentions.includes(member.participantId)
              const isRemote = member.hostId !== 'local'
              return (
                <button
                  key={`${member.hostId}:${member.participantId}`}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  disabled={!member.wakeable}
                  onClick={() => toggleMention(member)}
                  className={cn(
                    'flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs transition-colors duration-150',
                    member.wakeable
                      ? selected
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
                      ? 'Read-only'
                      : isRemote
                        ? 'Remote'
                        : selected
                          ? 'Selected'
                          : 'Will wake'}
                  </span>
                </button>
              )
            })}
          </div>
        </div>
      ) : null}

      <div className="rounded-2xl border border-border bg-card/85 px-3.5 pt-2.5 pb-2 shadow-xs backdrop-blur-xl transition-colors focus-within:border-ring/60">
        {resolvingQuestion ? (
          <div className="mb-2 flex items-center gap-2 rounded-lg border border-status-warning-border bg-status-warning-background px-2.5 py-1 text-2xs text-status-warning-text">
            <span className="shrink-0 font-semibold">Deciding #{resolvingQuestion.seq}</span>
            <span className="min-w-0 flex-1 truncate text-foreground">
              {resolvingQuestion.digest}
            </span>
            <button
              type="button"
              onClick={onClearResolvingQuestion}
              className="shrink-0 rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-foreground"
              aria-label="Cancel resolving question"
            >
              <X className="size-3" />
            </button>
          </div>
        ) : null}

        {activeMentions.length > 0 ? (
          <div className="mb-1.5 flex flex-wrap items-center gap-1">
            {activeMentions.map((id) => {
              const member = nonHumanMembers.find((m) => m.participantId === id)
              const label = member ? resolveName(member) : id
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => member && toggleMention(member)}
                  className="inline-flex items-center gap-1 rounded-full border border-agent-working/35 bg-agent-working/15 px-2 py-0.5 text-2xs font-medium text-agent-working-text transition-colors hover:bg-agent-working/25"
                >
                  <span>@{label}</span>
                  <X className="size-2.5" aria-hidden="true" />
                </button>
              )
            })}
          </div>
        ) : null}

        <textarea
          ref={textareaRef}
          value={text}
          disabled={isDisabled}
          rows={2}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={handleKeyDown}
          placeholder={effectivePlaceholder}
          aria-label="Topic message"
          className="max-h-40 min-h-11 w-full resize-none bg-transparent text-sm leading-5 text-foreground outline-none placeholder:text-muted-foreground/70 disabled:opacity-50"
        />

        <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
          <div className="flex items-center gap-0.5" role="group" aria-label="Event kind">
            {COMPOSER_KIND_CHOICES.map((option) => {
              const isActive = effectiveKind === option.value
              return (
                <button
                  key={option.value}
                  type="button"
                  disabled={
                    isDisabled || (resolvingQuestion !== null && option.value !== 'decision')
                  }
                  aria-pressed={isActive}
                  onClick={() => setKind(option.value)}
                  className={cn(
                    'cursor-pointer rounded-md px-2 py-0.5 text-2xs font-medium transition-colors duration-150 outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50',
                    isActive
                      ? 'bg-accent text-foreground'
                      : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
                  )}
                >
                  {option.label}
                </button>
              )
            })}
          </div>

          <button
            type="button"
            disabled={isDisabled || nonHumanMembers.length === 0}
            onClick={() => setMentionPickerOpen((open) => !open)}
            className={cn(
              'inline-flex cursor-pointer items-center gap-1 rounded-md px-1.5 py-0.5 text-2xs font-medium transition-colors duration-150 outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50',
              mentionPickerOpen
                ? 'bg-accent text-foreground'
                : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
            )}
            aria-label="Toggle mention picker"
          >
            <AtSign className="size-3" aria-hidden="true" />
            <span>Wake</span>
          </button>

          <span
            data-slot="topic-wake-hint"
            className={cn(
              'inline-flex min-w-0 items-center gap-1 text-2xs',
              wakeNames.length > 0 ? 'text-agent-working-text' : 'text-muted-foreground'
            )}
          >
            {wakeNames.length > 0 ? (
              <>
                <Zap className="size-3 shrink-0" aria-hidden="true" />
                <span className="truncate">Will wake {wakeNames.join(', ')}</span>
              </>
            ) : (
              <>
                <BellOff className="size-3 shrink-0" aria-hidden="true" />
                <span>Wakes nobody</span>
              </>
            )}
          </span>

          <button
            type="button"
            disabled={!canSubmit}
            onClick={handleSubmit}
            aria-label="Send"
            className={cn(
              'ml-auto inline-flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-full transition-[transform,background-color,color] duration-150 ease-out active:scale-[0.95] focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none disabled:cursor-default',
              canSubmit
                ? 'bg-foreground text-background hover:bg-foreground/90'
                : 'bg-secondary text-muted-foreground opacity-60'
            )}
          >
            {submitting ? (
              <Loader2
                className="size-3.5 animate-spin motion-reduce:animate-none"
                aria-hidden="true"
              />
            ) : (
              <ArrowUp className="size-3.5" aria-hidden="true" />
            )}
          </button>
        </div>
      </div>
    </div>
  )
}
