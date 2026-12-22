import type {
  TopicEventRecord,
  TopicMemberRecord,
  TopicRecord
} from '../../shared/topics/topic-schema'

// Treat participant-supplied content as inline text, including paths and closing notes.
function text(value: string): string {
  return value
    .trim()
    .replace(/\s+/g, ' ')
    .replace(/[\\`*_{}[\]<>|~]/g, '\\$&')
}

function section(title: string, rows: string[]): string {
  return `## ${title}\n\n${rows.length ? rows.map((row) => `- ${row}`).join('\n') : 'None'}`
}

export function topicArchiveMarkdown(
  topic: TopicRecord,
  members: readonly TopicMemberRecord[],
  events: readonly TopicEventRecord[],
  summary?: string
): string {
  const questions = new Map<number, string>()
  const decisions: string[] = []
  const artifacts: string[] = []
  for (const event of events) {
    const label = `#${event.seq} ${text(event.digest)}`
    if (event.kind === 'question') {
      questions.set(event.seq, label)
    }
    if (event.resolvesSeq !== undefined) {
      decisions.push(`${questions.get(event.resolvesSeq) ?? `#${event.resolvesSeq}`} → ${label}`)
      questions.delete(event.resolvesSeq)
    }
    if (event.kind === 'artifact' || event.artifacts.length) {
      artifacts.push([label, ...event.artifacts.map(text)].join(' · '))
    }
  }
  return [
    `# ${text(topic.title)}`,
    `## Goal\n\n${text(topic.title)}`,
    ...(summary?.trim() ? [`## Closing note\n\n${text(summary)}`] : []),
    section('Decisions', decisions),
    section('Artifacts', artifacts),
    section('Open questions', [...questions.values()]),
    section(
      'Participants',
      members.map((member) =>
        [member.roleLabel, member.participantId, member.hostId]
          .filter((s): s is string => !!s)
          .map(text)
          .join(' · ')
      )
    )
  ].join('\n\n')
}
