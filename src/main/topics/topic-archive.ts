import type {
  TopicEventRecord,
  TopicMemberRecord,
  TopicRecord
} from '../../shared/topics/topic-schema'
import {
  topicArchiveSection as section,
  topicArchiveText as text
} from '../../shared/topics/topic-archive-markdown'

type ArchiveEvent = Pick<TopicEventRecord, 'seq' | 'kind' | 'resolvesSeq' | 'digest' | 'artifacts'>

export function topicArchiveMarkdown(
  topic: TopicRecord,
  members: readonly TopicMemberRecord[],
  events: readonly ArchiveEvent[],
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
