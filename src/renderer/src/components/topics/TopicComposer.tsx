import { useMemo, useState } from 'react'
import type { JSX, KeyboardEvent } from 'react'
import { AtSign, Loader2, Send } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { ShortcutKeyCombo } from '@/components/ui/ShortcutKeyCombo'
import { Textarea } from '@/components/ui/textarea'
import { cn } from '@/lib/class-names'
import type { TopicEventKind, TopicMemberRecord } from '../../../../shared/topics/topic-schema'

export type TopicComposerSubmitPayload = {
  kind: TopicEventKind
  digest: string
  body: string
  mentions: string[]
}

export type TopicComposerProps = {
  members: readonly TopicMemberRecord[]
  onSubmit?: (payload: TopicComposerSubmitPayload) => void | Promise<void>
  disabled?: boolean
  submitting?: boolean
  defaultKind?: TopicEventKind
  placeholder?: string
  className?: string
}

const EVENT_KIND_OPTIONS: readonly { value: TopicEventKind; label: string }[] = [
  { value: 'note', label: 'Note' },
  { value: 'question', label: 'Question' },
  { value: 'decision', label: 'Decision' },
  { value: 'artifact', label: 'Artifact' },
  { value: 'summary', label: 'Summary' }
]

function deriveDigestFromBody(body: string): string {
  const firstLine =
    body
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0) ?? ''
  if (firstLine.length <= 120) {
    return firstLine
  }
  return `${firstLine.slice(0, 119).trimEnd()}…`
}

export function TopicComposer({
  members,
  onSubmit,
  disabled = false,
  submitting = false,
  defaultKind = 'note',
  placeholder = 'Write a message…',
  className
}: TopicComposerProps): JSX.Element {
  const [kind, setKind] = useState<TopicEventKind>(defaultKind)
  const [digest, setDigest] = useState('')
  const [body, setBody] = useState('')
  const [selectedMentions, setSelectedMentions] = useState<string[]>([])

  const isMac = typeof navigator !== 'undefined' && navigator.userAgent.includes('Mac')
  const shortcutKeys = useMemo(() => [isMac ? '⌘' : 'Ctrl', '↵'], [isMac])

  const wakeableMembers = useMemo(() => members.filter((member) => member.wakeable), [members])

  const wakeableIdSet = useMemo(
    () => new Set(wakeableMembers.map((member) => member.participantId)),
    [wakeableMembers]
  )

  const activeMentions = useMemo(
    () => selectedMentions.filter((participantId) => wakeableIdSet.has(participantId)),
    [selectedMentions, wakeableIdSet]
  )

  const isDisabled = disabled || submitting
  const trimmedDigest = digest.trim()
  const trimmedBody = body.trim()
  const canSubmit = !isDisabled && (trimmedBody.length > 0 || trimmedDigest.length > 0)

  const toggleMention = (participantId: string): void => {
    if (isDisabled || !wakeableIdSet.has(participantId)) {
      return
    }
    setSelectedMentions((prev) =>
      prev.includes(participantId)
        ? prev.filter((id) => id !== participantId)
        : [...prev, participantId]
    )
  }

  const handleSubmit = (): void => {
    if (!canSubmit) {
      return
    }
    const effectiveDigest =
      trimmedDigest.length > 0 ? trimmedDigest : deriveDigestFromBody(trimmedBody)
    if (effectiveDigest.length === 0) {
      return
    }

    const payload: TopicComposerSubmitPayload = {
      kind,
      digest: effectiveDigest,
      body: trimmedBody,
      mentions: activeMentions
    }

    setDigest('')
    setBody('')
    setSelectedMentions([])
    void onSubmit?.(payload)
  }

  const handleShortcutKeyDown = (
    event: KeyboardEvent<HTMLInputElement | HTMLTextAreaElement>
  ): void => {
    const hasPrimaryMod = isMac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey
    if (hasPrimaryMod && event.key === 'Enter' && !event.shiftKey && !event.altKey) {
      event.preventDefault()
      handleSubmit()
    }
  }

  return (
    <div
      data-slot="topic-composer"
      className={cn(
        'flex min-w-0 shrink-0 flex-col gap-2.5 border-t border-border bg-background px-4 py-3',
        className
      )}
    >
      <div className="flex min-w-0 items-start gap-2">
        <span className="inline-flex shrink-0 items-center gap-1 pt-0.5 text-2xs font-medium text-muted-foreground">
          <AtSign className="size-3 shrink-0" aria-hidden="true" />
          <span>Wake</span>
        </span>
        <div
          className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5"
          role="group"
          aria-label="Wakeable mentions"
        >
          {wakeableMembers.length === 0 ? (
            <span className="pt-0.5 text-2xs text-muted-foreground">No wakeable members</span>
          ) : (
            wakeableMembers.map((member) => {
              const label = member.roleLabel?.trim() || member.participantId
              const isSelected = activeMentions.includes(member.participantId)
              const isRemote = member.hostId !== 'local'

              return (
                <button
                  key={`${member.hostId}:${member.participantId}`}
                  type="button"
                  disabled={isDisabled}
                  aria-pressed={isSelected}
                  onClick={() => toggleMention(member.participantId)}
                  className={cn(
                    'inline-flex max-w-48 min-w-0 cursor-pointer items-center gap-1 rounded-full border px-2 py-0.5 text-2xs font-medium transition-[color,background-color,border-color,transform] duration-150 ease-out outline-none focus-visible:ring-2 focus-visible:ring-ring active:scale-[0.97] disabled:pointer-events-none disabled:opacity-50 motion-reduce:transition-none',
                    isSelected
                      ? 'border-foreground/40 bg-foreground text-background'
                      : 'border-border bg-secondary/50 text-muted-foreground hover:bg-accent hover:text-accent-foreground'
                  )}
                  title={isRemote ? `${label} (${member.hostId})` : label}
                >
                  <span className="truncate">@{label}</span>
                  {isRemote ? (
                    <span className="max-w-20 shrink-0 truncate text-3xs opacity-75">
                      {member.hostId}
                    </span>
                  ) : null}
                </button>
              )
            })
          )}
        </div>
      </div>

      <Input
        type="text"
        density="compact"
        value={digest}
        disabled={isDisabled}
        onChange={(event) => setDigest(event.target.value)}
        onKeyDown={handleShortcutKeyDown}
        placeholder="One-line digest (optional)"
        aria-label="One-line digest"
      />

      <Textarea
        value={body}
        disabled={isDisabled}
        rows={3}
        onChange={(event) => setBody(event.target.value)}
        onKeyDown={handleShortcutKeyDown}
        placeholder={placeholder}
        aria-label="Topic message"
      />

      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
        <div
          className="flex min-w-0 flex-wrap items-center gap-1"
          role="group"
          aria-label="Event kind"
        >
          {EVENT_KIND_OPTIONS.map((option) => {
            const isActive = kind === option.value
            return (
              <button
                key={option.value}
                type="button"
                disabled={isDisabled}
                aria-pressed={isActive}
                onClick={() => setKind(option.value)}
                className={cn(
                  'cursor-pointer rounded-md border px-2 py-0.5 text-2xs font-medium transition-[color,background-color,border-color] duration-150 ease-out outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50 motion-reduce:transition-none',
                  isActive
                    ? 'border-border bg-accent text-accent-foreground'
                    : 'border-transparent text-muted-foreground hover:bg-accent/60 hover:text-foreground'
                )}
              >
                {option.label}
              </button>
            )
          })}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <ShortcutKeyCombo keys={shortcutKeys} size="compact" />
          <Button
            type="button"
            variant="composer-primary"
            size="toolbar"
            disabled={!canSubmit}
            onClick={handleSubmit}
            className="active:scale-[0.97] transition-transform duration-150 ease-out motion-reduce:transition-none"
          >
            {submitting ? (
              <Loader2
                className="size-3.5 animate-spin motion-reduce:animate-none"
                aria-hidden="true"
              />
            ) : (
              <Send className="size-3.5" aria-hidden="true" />
            )}
            <span>{submitting ? 'Sending…' : 'Send'}</span>
          </Button>
        </div>
      </div>
    </div>
  )
}
