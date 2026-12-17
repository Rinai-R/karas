import type { JSX } from 'react'
import { BellOff, Bot, Cpu, User, Users } from 'lucide-react'

import { Badge } from '@/components/ui/badge'
import { cn } from '@/lib/class-names'
import type {
  TopicMemberRecord,
  TopicParticipantKind
} from '../../../../shared/topics/topic-schema'

export type TopicMemberBarProps = {
  members: readonly TopicMemberRecord[]
  className?: string
}

function ParticipantKindIcon({ kind }: { kind: TopicParticipantKind }): JSX.Element {
  if (kind === 'bot') {
    return <Bot className="size-3 shrink-0 text-muted-foreground" aria-hidden="true" />
  }
  if (kind === 'worker') {
    return <Cpu className="size-3 shrink-0 text-muted-foreground" aria-hidden="true" />
  }
  return <User className="size-3 shrink-0 text-muted-foreground" aria-hidden="true" />
}

export function TopicMemberBar({ members, className }: TopicMemberBarProps): JSX.Element {
  return (
    <div
      data-slot="topic-member-bar"
      className={cn(
        'flex min-w-0 shrink-0 items-center gap-2 border-b border-border bg-background/60 px-4 py-2',
        className
      )}
    >
      <div
        className="inline-flex shrink-0 items-center gap-1 text-2xs font-medium text-muted-foreground"
        aria-label={`${members.length} topic ${members.length === 1 ? 'member' : 'members'}`}
      >
        <Users className="size-3.5 shrink-0" aria-hidden="true" />
        <span className="tabular-nums">{members.length}</span>
      </div>

      <div className="scrollbar-sleek flex min-w-0 flex-1 items-center gap-1.5 overflow-x-auto py-0.5">
        {members.length === 0 ? (
          <span className="text-2xs text-muted-foreground">No members</span>
        ) : (
          members.map((member) => {
            const label = member.roleLabel?.trim() || member.participantId
            const hostLabel = member.hostId === 'local' ? 'local' : member.hostId

            return (
              <div
                key={`${member.hostId}:${member.participantId}`}
                data-slot="topic-member-chip"
                data-wakeable={member.wakeable ? 'true' : 'false'}
                className={cn(
                  'inline-flex max-w-56 min-w-0 shrink-0 items-center gap-1.5 rounded-full border border-border px-2 py-0.5 text-2xs',
                  member.wakeable
                    ? 'bg-secondary/60 text-foreground'
                    : 'border-dashed bg-muted/40 text-muted-foreground'
                )}
              >
                <ParticipantKindIcon kind={member.participantKind} />
                <span className="min-w-0 truncate font-medium" title={label}>
                  {label}
                </span>
                <Badge variant="hostContext" className="max-w-24 shrink-0">
                  <span className="truncate" title={hostLabel}>
                    {hostLabel}
                  </span>
                </Badge>
                {!member.wakeable ? (
                  <span
                    className="inline-flex shrink-0 items-center text-muted-foreground/80"
                    title="Passive member (not wakeable)"
                  >
                    <BellOff className="size-3 shrink-0" aria-hidden="true" />
                    <span className="sr-only">Not wakeable</span>
                  </span>
                ) : null}
              </div>
            )
          })
        )}
      </div>
    </div>
  )
}
