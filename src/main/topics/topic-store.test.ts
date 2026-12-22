import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import Database from '../sqlite/sync-database'
import { CREATE_TOPIC_TABLES_SQL } from '../runtime/orchestration/db/schema/create-topic-tables-sql'
import type { TopicAuthor } from '../../shared/topics/topic-schema'
import { TopicStore } from './topic-store'

const OWNER: TopicAuthor = { kind: 'human', id: 'human:owner' }
const BOT: TopicAuthor = { kind: 'bot', id: 'bot-lead' }
const WORKER: TopicAuthor = { kind: 'worker', id: 'worker-a' }

describe('Topic store rules', () => {
  let db: Database.Database
  let store: TopicStore
  let topicId: string

  beforeEach(() => {
    db = new Database(':memory:')
    db.exec('PRAGMA foreign_keys = ON;')
    db.exec(CREATE_TOPIC_TABLES_SQL)
    store = new TopicStore(db)
    topicId = store.createTopic({ ownerBotId: BOT.id, title: 'Release' }).id
    for (const id of ['worker-a', 'worker-b']) {
      store.addMember({
        topicId,
        participantKind: 'worker',
        hostId: 'local',
        participantId: id,
        wakeable: true
      })
    }
  })

  afterEach(() => {
    db.close()
  })

  const post = (
    author: TopicAuthor,
    extra: { mentions?: string[]; clientMessageId?: string } = {}
  ) =>
    store.postEvent(
      { topicId, kind: 'note', digest: `${author.id} says`, body: '', ...extra },
      author
    )

  it('posts only as a member, to members, and never once archived', () => {
    expect(() => post({ kind: 'worker', id: 'stranger' })).toThrow('not a member')
    expect(() => post(OWNER, { mentions: ['nobody'] })).toThrow('Not members of this Topic: nobody')
    store.archiveTopic({ topicId, summary: 'Done' }, BOT)
    expect(() => post(OWNER)).toThrow('archived')
    expect(() =>
      store.addMember({ topicId, participantKind: 'bot', hostId: 'local', participantId: 'late' })
    ).toThrow('archived')
  })

  it('answers a retried client message id once, and only for its own author', () => {
    const first = post(BOT, { clientMessageId: 'm1' })
    const retry = post(BOT, { clientMessageId: 'm1' })
    expect(first.inserted).toBe(true)
    expect(retry).toEqual({ event: first.event, inserted: false })
    expect(() => post(WORKER, { clientMessageId: 'm1' })).toThrow('another author')
    expect(() => post({ kind: 'worker', id: 'stranger' }, { clientMessageId: 'm1' })).toThrow(
      'not a member'
    )
    store.archiveTopic({ topicId, summary: 'Done' }, BOT)
    expect(() => post(BOT, { clientMessageId: 'm1' })).toThrow('archived')
  })

  it('keeps the person a never-woken local human, whatever a write says', () => {
    store.addMember({
      topicId,
      participantKind: 'bot',
      hostId: 'local',
      participantId: 'bot-quiet'
    })
    expect(store.getMember(topicId, 'bot-quiet')?.wakeable).toBe(false)
    store.addMember({
      topicId,
      participantKind: 'worker',
      hostId: 'far-away',
      participantId: 'human:owner',
      wakeable: true
    })
    expect(store.getMember(topicId, 'human:owner')).toMatchObject({
      participantKind: 'human',
      hostId: 'local',
      wakeable: false
    })
  })

  it('lets a worker mention a worker, and settles each question with one decision only', () => {
    expect(post(WORKER, { mentions: ['worker-b'] }).event.mentions).toEqual(['worker-b'])
    const question = store.postEvent(
      { topicId, kind: 'question', digest: 'Skip Wayland on Windows?', body: '' },
      WORKER
    ).event
    const settle = (kind: 'decision' | 'note', resolvesSeq: number) =>
      store.postEvent({ topicId, kind, digest: 'Skip it', body: '', resolvesSeq }, OWNER)
    expect(() => settle('note', question.seq)).toThrow('Only a decision')
    expect(() => settle('decision', 1)).toThrow('is not a question')
    expect(store.views.openQuestions(topicId, 'worker-a').map((q) => q.seq)).toEqual([question.seq])
    expect(settle('decision', question.seq).event.resolvesSeq).toBe(question.seq)
    expect(store.views.openQuestions(topicId, 'worker-a')).toEqual([])
    expect(() => settle('decision', question.seq)).toThrow('already decided')
  })

  it('archives only settled decisions, artifacts, open questions and participants without chat or markup injection', () => {
    post(BOT)
    const add = (
      kind: 'question' | 'artifact' | 'decision',
      digest: string,
      resolvesSeq?: number,
      artifacts?: string[]
    ) =>
      store.postEvent(
        { topicId, kind, digest, body: 'private details', resolvesSeq, artifacts },
        BOT
      ).event
    const question = add('question', 'Ship today?')
    add('decision', 'Yes', question.seq)
    add('decision', 'Unrelated')
    add('artifact', 'Build', undefined, ['out/file.zip'])
    add('question', 'Next?\n## Extra')
    const archived = store.archiveTopic({ topicId, summary: 'Closed' }, OWNER)
    const markdown = archived.event.body
    expect(markdown).toContain('## Goal\n\nRelease')
    expect(markdown).toContain('## Decisions\n\n- #2 Ship today? → #3 Yes')
    expect(markdown).toContain('## Artifacts\n\n- #5 Build · out/file.zip')
    expect(markdown).toContain('## Open questions\n\n- #6 Next? ## Extra')
    expect(markdown).toMatch(/## Participants[\s\S]*worker-a/)
    expect(markdown).not.toMatch(/private details|Unrelated|bot-lead says|\n## Extra/)
    expect(new TopicStore(db).views.eventAt(topicId, archived.event.seq)?.body).toBe(markdown)
  })

  it('reads from the reader’s position a page at a time and counts the person’s unread', () => {
    for (let i = 0; i < 260; i += 1) {
      post(BOT)
    }
    expect(store.views.listTopics('human:owner')[0]?.unreadCount).toBe(260)
    expect(() => store.readEvents('stranger', { topicId })).toThrow('not a member')

    const page = store.readEvents('human:owner', { topicId })
    expect(page.map((e) => e.seq)).toEqual(Array.from({ length: 50 }, (_, i) => i + 1))
    expect(store.views.listTopics('human:owner')[0]?.unreadCount).toBe(210)
    // A limit above the maximum still returns at most 200.
    const big = store.readEvents('human:owner', { topicId, limit: 500 })
    expect(big).toHaveLength(200)
    expect(store.readEvents('human:owner', { topicId })).toHaveLength(10)
    expect(store.readEvents('human:owner', { topicId })).toEqual([])
  })
})
