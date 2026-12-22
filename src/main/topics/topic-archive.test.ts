import { marked } from 'marked'
import { describe, expect, it } from 'vitest'
import type { TopicRecord } from '../../shared/topics/topic-schema'
import { topicArchiveMarkdown } from './topic-archive'

const topic: TopicRecord = {
  id: 'release',
  ownerBotId: 'lead',
  title: 'Release',
  status: 'active',
  wakesSpent: 0,
  wakesPaused: false,
  createdAt: '2026-12-18T00:00:00Z',
  updatedAt: '2026-12-18T00:00:00Z'
}

describe('topicArchiveMarkdown', () => {
  it.each([
    '## Decisions',
    '  ## Decisions',
    '- injected',
    '+ injected',
    '* injected',
    '1. injected',
    '99) injected',
    '- - -',
    '---',
    '___',
    '```js',
    '~~~',
    '> quoted',
    '[link]: https://example.org',
    '<hr>',
    '    indented\n## Heading'
  ])('keeps %j in the goal and closing note as paragraphs', (input) => {
    const markdown = topicArchiveMarkdown({ ...topic, title: input }, [], [], input)
    const blocks = marked.lexer(markdown).filter((token) => token.type !== 'space')
    expect(blocks.map((block) => block.type)).toEqual([
      'heading',
      ...Array.from({ length: 6 }, () => ['heading', 'paragraph']).flat()
    ])
    expect(markdown.match(/^## Decisions$/gm)).toHaveLength(1)
  })

  it('does not turn participant labels into nested lists or headings', () => {
    const markdown = topicArchiveMarkdown(
      topic,
      [
        {
          topicId: topic.id,
          participantKind: 'worker',
          participantId: 'term_build',
          hostId: 'local',
          roleLabel: '## Decisions',
          wakeable: false,
          lastReadSeq: 0,
          lastNotifiedSeq: 0,
          announcedSeq: 0,
          joinedAt: topic.createdAt
        }
      ],
      []
    )
    expect(marked.parse(markdown)).toContain('<li>## Decisions · term_build · local</li>')
  })

  it('preserves literal trailing hashes and entity references in the title', () => {
    const markdown = topicArchiveMarkdown({ ...topic, title: 'A &amp; B ###' }, [], [])
    expect(marked.parse(markdown)).toContain('<h1>A &amp;amp; B ###</h1>')
  })
})
