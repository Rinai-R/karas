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
    expect(() => post(WORKER, { mentions: ['worker-b'] })).toThrow(
      'Workers cannot @-mention other workers'
    )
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

  it('reads from the reader’s position a page at a time and counts the person’s unread', () => {
    for (let i = 0; i < 260; i += 1) {
      post(BOT)
    }
    expect(store.listTopics()[0]?.unreadCount).toBe(260)
    expect(() => store.readEvents({ topicId, participantId: 'stranger' })).toThrow('not a member')

    const page = store.readEvents({ topicId, participantId: 'human:owner' })
    expect(page.map((e) => e.seq)).toEqual(Array.from({ length: 50 }, (_, i) => i + 1))
    expect(store.listTopics()[0]?.unreadCount).toBe(210)
    // A limit above the maximum still returns at most 200.
    const big = store.readEvents({ topicId, participantId: 'human:owner', limit: 500 })
    expect(big).toHaveLength(200)
    expect(store.readEvents({ topicId, participantId: 'human:owner' })).toHaveLength(10)
    expect(store.readEvents({ topicId, participantId: 'human:owner' })).toEqual([])
  })
})
