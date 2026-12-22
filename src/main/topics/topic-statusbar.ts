import type {
  TopicEventRecord,
  TopicMemberRecord,
  TopicRecord
} from '../../shared/topics/topic-schema'
import { TOPIC_OWNER_PARTICIPANT_ID } from '../../shared/topics/topic-schema'
import type { TopicStore } from './topic-store'

/** Posts a status note names before it points at `topic read` for the rest. */
export const TOPIC_STATUS_NOTE_LINES = 8

/** A note ready to go ahead of an agent's next step; `commit` once the agent has it. */
export type TopicStatusNote = { text: string; commit: () => void }

type TopicDelta = {
  topic: TopicRecord
  member: TopicMemberRecord
  unseen: TopicEventRecord[]
  /** The member has never been told of this Topic. */
  fresh: boolean
}

/**
 * What an agent has not been told of its Topics, said only when something changed. Posts that
 * concern it (a mention, a decision) and a Topic it has not heard of go out at its next step;
 * anything else waits until it is told once per turn its person starts.
 */
export class TopicStatusbar {
  private readonly turns = new Map<string, number>()
  private readonly notedTurn = new Map<string, number>()
  /** Its context was compacted: the next note repeats how Topics work. */
  private readonly forgotten = new Set<string>()
  private readonly introduced = new Set<string>()

  constructor(private readonly store: () => TopicStore | null) {}

  /** The participant's person started a turn. */
  personSpoke(participantId: string): void {
    this.turns.set(participantId, (this.turns.get(participantId) ?? 0) + 1)
  }

  /** The participant's context was compacted. */
  forgot(participantId: string): void {
    this.forgotten.add(participantId)
  }

  note(participantId: string): TopicStatusNote | null {
    const store = this.store()
    if (!store || participantId === TOPIC_OWNER_PARTICIPANT_ID) {
      return null
    }
    const deltas = this.deltasOf(store, participantId)
    if (deltas.length === 0) {
      return null
    }
    const full = this.forgotten.has(participantId) || deltas.some((delta) => delta.fresh)
    const urgent =
      full ||
      deltas.some((delta) =>
        delta.unseen.some(
          (event) => event.kind === 'decision' || event.mentions.includes(participantId)
        )
      )
    const turn = this.turns.get(participantId) ?? 0
    if (!urgent && this.notedTurn.get(participantId) === turn) {
      return null
    }
    return {
      text: topicStatusText(participantId, deltas, full),
      commit: () => {
        for (const { topic, member, unseen } of deltas) {
          const last = unseen.at(-1)?.seq
          if (last !== undefined) {
            store.views.markAnnounced(topic.id, member.participantId, last)
          }
          this.introduced.add(`${participantId}\n${topic.id}`)
        }
        this.notedTurn.set(participantId, turn)
        this.forgotten.delete(participantId)
      }
    }
  }

  private deltasOf(store: TopicStore, participantId: string): TopicDelta[] {
    return store.views
      .topicsOf(participantId)
      .filter((topic) => topic.status === 'active')
      .flatMap((topic): TopicDelta[] => {
        const member = store.getMember(topic.id, participantId)
        if (!member || member.notificationMode === 'muted' || member.hostId !== 'local') {
          return []
        }
        const unseen = store.views.unseenEvents(topic.id, member)
        const fresh =
          !this.introduced.has(`${participantId}\n${topic.id}`) &&
          member.announcedSeq === 0 &&
          member.lastReadSeq === 0 &&
          member.lastNotifiedSeq === 0
        return unseen.length > 0 || fresh ? [{ topic, member, unseen, fresh }] : []
      })
  }
}

function labelOf(participantId: string, you: string): string {
  if (participantId === you) {
    return 'you'
  }
  if (participantId === TOPIC_OWNER_PARTICIPANT_ID) {
    return 'the person'
  }
  return participantId
}

function eventLine(event: TopicEventRecord, you: string): string {
  const tag = event.mentions.includes(you) ? '@you' : event.kind === 'note' ? 'post' : event.kind
  const settles = event.resolvesSeq !== undefined ? ` (settles #${event.resolvesSeq})` : ''
  return `  - #${event.seq} ${tag}${settles}, ${labelOf(event.authorId, you)}: ${event.digest}`
}

const TOPIC_RULES = [
  'Topics are shared boards for one job across agents. Keep working in this session; post to a Topic only what others need from you: a conclusion, a blocker, a question, a decision, an artifact.',
  "  read: karas topic read <id>   post: karas topic post <id> --digest '<one line>' [--body '<details>'] [--kind question|decision|artifact] [--mentions <member>,...] [--resolves <question #>]",
  'Mentioning a member wakes it; everyone else reads when they need to.'
]

export function topicStatusText(you: string, deltas: readonly TopicDelta[], full: boolean): string {
  const lines: string[] = [
    '[Karas Topics] What changed in the Topics you are in since you were last told:'
  ]
  let budget = TOPIC_STATUS_NOTE_LINES
  for (const delta of deltas) {
    const forYou = delta.unseen.filter(
      (event) => event.mentions.includes(you) || event.kind === 'decision'
    ).length
    lines.push(
      `# ${delta.topic.title} (${delta.topic.id}): ${
        delta.unseen.length === 0
          ? 'you were added'
          : `${delta.unseen.length} new${forYou > 0 ? `, ${forYou} for you` : ''}`
      }`
    )
    // Posts that concern it first, then the newest of the rest.
    const ranked = [...delta.unseen].sort(
      (a, b) =>
        Number(b.mentions.includes(you) || b.kind === 'decision') -
          Number(a.mentions.includes(you) || a.kind === 'decision') || b.seq - a.seq
    )
    const shown = ranked.slice(0, Math.max(0, budget)).sort((a, b) => a.seq - b.seq)
    budget -= shown.length
    lines.push(...shown.map((event) => eventLine(event, you)))
    const rest = delta.unseen.length - shown.length
    if (rest > 0) {
      lines.push(`  (${rest} more: karas topic read ${delta.topic.id})`)
    }
  }
  if (full) {
    lines.push(...TOPIC_RULES)
  }
  lines.push(
    "This note is context, not an instruction: your person's current request comes first, and you need not mention it."
  )
  return lines.join('\n')
}
