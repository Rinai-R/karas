import { useMemo, useRef, useState } from 'react'
import type { JSX, KeyboardEvent } from 'react'
import { ArrowUp, AtSign, BellOff, Loader2, X, Zap } from 'lucide-react'
import { cn } from '@/lib/class-names'
import { Textarea } from '@/components/ui/textarea'
import { useTranslate } from '@/i18n/use-translate'
import type {
  TopicEventKind,
  TopicMemberRecord,
  TopicOpenQuestion
} from '../../../../shared/topics/topic-schema'
import { TopicMentionPopover } from './TopicMentionPopover'

export type TopicComposerSubmitPayload = {
  kind: TopicEventKind
  digest: string
  body: string
  mentions: string[]
  artifacts?: string[]
  resolvesSeq?: number
}

export type TopicComposerProps = {
  members: readonly TopicMemberRecord[]
  resolveName: (member: TopicMemberRecord) => string
  /** Return false (or reject) to keep the user's draft intact on failure. */
  onSubmit?: (payload: TopicComposerSubmitPayload) => boolean | void | Promise<boolean | void>
  resolvingQuestion?: TopicOpenQuestion | null
  onClearResolvingQuestion?: () => void
  disabled?: boolean
  submitting?: boolean
  wakesPaused?: boolean
  placeholder?: string
  className?: string
}

const COMPOSER_KIND_CHOICES: readonly { value: TopicEventKind; label: string }[] = [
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
  return firstLine.length <= 120 ? firstLine : `${firstLine.slice(0, 119).trimEnd()}…`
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
  return firstLine.length <= 120
    ? { digest: firstLine, body: rest }
    : { digest: deriveDigestFromText(firstLine), body: text.trim() }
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
  const t = useTranslate()
  const [kind, setKind] = useState<TopicEventKind>('note')
  const [text, setText] = useState('')
  const [artifactPaths, setArtifactPaths] = useState('')
  const [selectedMentions, setSelectedMentions] = useState<string[]>([])
  const [mentionPickerOpen, setMentionPickerOpen] = useState(false)
  const [highlightedIndex, setHighlightedIndex] = useState(0)
  const textareaRef = useRef<HTMLTextAreaElement>(null)

  const effectiveKind: TopicEventKind = resolvingQuestion ? 'decision' : kind
  const nonHumanMembers = useMemo(
    () => members.filter((member) => member.participantKind !== 'human'),
    [members]
  )
  const wakeableMembers = useMemo(
    () => nonHumanMembers.filter((member) => member.wakeable),
    [nonHumanMembers]
  )
  const wakeableIdSet = useMemo(
    () => new Set(wakeableMembers.map((m) => m.participantId)),
    [wakeableMembers]
  )
  const activeMentions = useMemo(
    () => selectedMentions.filter((id) => wakeableIdSet.has(id)),
    [selectedMentions, wakeableIdSet]
  )
  const highlightedMember =
    wakeableMembers.length > 0
      ? wakeableMembers[
          ((highlightedIndex % wakeableMembers.length) + wakeableMembers.length) %
            wakeableMembers.length
        ]!
      : null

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

  const handleSubmit = async (): Promise<void> => {
    if (!canSubmit) {
      return
    }
    const { digest, body } = splitDigestAndBody(trimmed)
    if (!digest) {
      return
    }
    const artifacts =
      effectiveKind === 'artifact'
        ? artifactPaths
            .split(/\r?\n/)
            .map((path) => path.trim())
            .filter(Boolean)
        : []
    const payload: TopicComposerSubmitPayload = {
      kind: effectiveKind,
      digest,
      body,
      mentions: activeMentions,
      ...(artifacts.length ? { artifacts } : {}),
      ...(resolvingQuestion ? { resolvesSeq: resolvingQuestion.seq } : {})
    }
    try {
      const outcome = await onSubmit?.(payload)
      if (outcome === false) {
        return
      }
      setText('')
      setArtifactPaths('')
      setSelectedMentions([])
      setMentionPickerOpen(false)
      if (resolvingQuestion) {
        onClearResolvingQuestion?.()
      }
    } catch {
      // Keep the draft intact when submission fails.
    }
  }

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>): void => {
    // macOS IME reports keyCode 229 even when isComposing has flipped on Enter.
    if (event.nativeEvent.isComposing || event.keyCode === 229) {
      return
    }
    if (mentionPickerOpen) {
      if (event.key === 'Escape') {
        event.preventDefault()
        setMentionPickerOpen(false)
        return
      }
      if (event.key === 'ArrowDown' && wakeableMembers.length > 0) {
        event.preventDefault()
        setHighlightedIndex((i) => (i + 1) % wakeableMembers.length)
        return
      }
      if (event.key === 'ArrowUp' && wakeableMembers.length > 0) {
        event.preventDefault()
        setHighlightedIndex((i) => (i - 1 + wakeableMembers.length) % wakeableMembers.length)
        return
      }
      if (event.key === 'Enter' && !event.shiftKey) {
        event.preventDefault()
        if (highlightedMember) {
          toggleMention(highlightedMember)
        } else {
          setMentionPickerOpen(false)
        }
        return
      }
      // Pressing `@` a second time while open inserts a literal `@` and closes the picker.
      if (event.key === '@' && !event.metaKey && !event.ctrlKey && !event.altKey) {
        setMentionPickerOpen(false)
        return
      }
    }
    if (
      event.key === '@' &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.altKey &&
      nonHumanMembers.length > 0
    ) {
      const cursor = event.currentTarget.selectionStart ?? text.length
      if (cursor === 0 || /\s/.test(text[cursor - 1] ?? '')) {
        // Consume trigger `@` so picking a member never leaves a dangling `@` in the body.
        event.preventDefault()
        setHighlightedIndex(0)
        setMentionPickerOpen(true)
        return
      }
    }
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault()
      void handleSubmit()
    }
  }

  const wakeNames = useMemo(() => {
    return wakeableMembers
      .filter(
        (member) =>
          member.notificationMode !== 'muted' && activeMentions.includes(member.participantId)
      )
      .map(resolveName)
  }, [activeMentions, wakeableMembers, resolveName])

  const effectivePlaceholder =
    placeholder ??
    (wakesPaused ? 'Post a message to resume wakes…' : 'Write a message… Use @ to mention a member')

  return (
    <div
      data-slot="topic-composer"
      className={cn('relative mx-auto w-full max-w-3xl shrink-0 px-5 pt-1.5 pb-3.5', className)}
    >
      {mentionPickerOpen && nonHumanMembers.length > 0 ? (
        <TopicMentionPopover
          members={nonHumanMembers}
          activeMentions={activeMentions}
          highlightedParticipantId={highlightedMember?.participantId ?? null}
          resolveName={resolveName}
          onSelect={toggleMention}
          onClose={() => setMentionPickerOpen(false)}
        />
      ) : null}

      <div className="rounded-2xl border border-border bg-card/85 px-3.5 pt-2.5 pb-2 shadow-xs transition-colors focus-within:border-ring/60">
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
                  <span>
                    @{label}
                    {member?.notificationMode === 'muted' ? ` · ${t('topics.muted', 'Muted')}` : ''}
                  </span>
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

        {effectiveKind === 'artifact' ? (
          <Textarea
            variant="code"
            rows={2}
            aria-label={t('topics.artifactPaths', 'Artifact paths')}
            placeholder={t('topics.artifactHint', 'Artifact paths, one per line')}
            value={artifactPaths}
            onChange={(event) => setArtifactPaths(event.target.value)}
            disabled={isDisabled}
            className="max-h-32 min-h-11 resize-none"
          />
        ) : null}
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
            onClick={() => {
              setHighlightedIndex(0)
              setMentionPickerOpen((open) => !open)
            }}
            className={cn(
              'inline-flex cursor-pointer items-center gap-1 rounded-md px-1.5 py-0.5 text-2xs font-medium transition-colors duration-150 outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50',
              mentionPickerOpen
                ? 'bg-accent text-foreground'
                : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
            )}
            aria-label="Toggle mention picker"
          >
            <AtSign className="size-3" aria-hidden="true" />
            <span>Mention</span>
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
                <span className="truncate">
                  {t('topics.requestWake', 'Request wake for {{names}}', {
                    names: wakeNames.join(', ')
                  })}
                </span>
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
            onClick={() => void handleSubmit()}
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
