import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import Database from '../sqlite/sync-database'
import { CREATE_TOPIC_TABLES_SQL } from '../runtime/orchestration/db/schema/create-topic-tables-sql'
import { TopicStore } from './topic-store'
import { formatUnreadDigestHint, planTopicDelivery } from './topic-delivery'

describe('TopicStore and topic delivery', () => {
  let db: Database.Database
  let store: TopicStore

  beforeEach(() => {
    db = new Database(':memory:')
    db.exec('PRAGMA foreign_keys = ON;')
    db.exec(CREATE_TOPIC_TABLES_SQL)
    store = new TopicStore(db)
  })

  afterEach(() => {
    db.close()
  })

  it('enforces mention authority, wake planning, idempotency, read cursors, and archiving', () => {
    const topic = store.createTopic({
      ownerBotId: 'bot-coordinator',
      title: 'Federation rollout',
      itemUid: 'item-42'
    })
    expect(topic.status).toBe('active')

    const localWorker = store.addMember({
      topicId: topic.id,
      participantKind: 'worker',
      hostId: 'host-local',
      participantId: 'worker-local',
      roleLabel: 'local-impl',
      wakeable: true
    })
    const remoteWorker = store.addMember({
      topicId: topic.id,
      participantKind: 'worker',
      hostId: 'host-remote',
      participantId: 'worker-remote',
      roleLabel: 'remote-impl',
      wakeable: true
    })
    const silentBot = store.addMember({
      topicId: topic.id,
      participantKind: 'bot',
      hostId: 'host-local',
      participantId: 'bot-observer',
      wakeable: false
    })
    expect(localWorker.wakeable).toBe(true)
    expect(remoteWorker.hostId).toBe('host-remote')
    expect(silentBot.wakeable).toBe(false)

    // Posting without mentions produces 0 wakes.
    const note = store.postEvent({
      topicId: topic.id,
      authorKind: 'bot',
      authorId: 'bot-coordinator',
      kind: 'note',
      digest: 'Initial plan posted',
      body: 'Full rollout checklist'
    })
    expect(note.seq).toBe(1)
    expect(planTopicDelivery(store, note)).toEqual([])

    // Worker attempting to @-mention another worker is rejected.
    expect(() =>
      store.postEvent({
        topicId: topic.id,
        authorKind: 'worker',
        authorId: 'worker-local',
        kind: 'question',
        digest: 'Hey remote worker',
        body: 'Can you run this?',
        mentions: ['worker-remote']
      })
    ).toThrow('Workers cannot @-mention other workers')

    // Human/bot mentioning a wakeable worker produces a minimal wake payload.
    const wakeEvent = store.postEvent({
      topicId: topic.id,
      authorKind: 'human',
      authorId: 'human-1',
      kind: 'decision',
      digest: 'Proceed with phase 2',
      body: 'Detailed instructions for local worker',
      mentions: ['worker-local']
    })
    expect(wakeEvent.seq).toBe(2)

    const wakes = planTopicDelivery(store, wakeEvent)
    expect(wakes).toHaveLength(1)
    expect(wakes[0]).toEqual({
      member: expect.objectContaining({
        participantId: 'worker-local',
        wakeable: true
      }),
      triggerEvent: wakeEvent,
      unreadCount: 2
    })

    // Mentioning a non-wakeable bot produces 0 wakes.
    const botMentionEvent = store.postEvent({
      topicId: topic.id,
      authorKind: 'bot',
      authorId: 'bot-coordinator',
      kind: 'artifact',
      digest: 'Uploaded trace',
      body: 'Trace attached',
      mentions: ['bot-observer'],
      artifacts: ['trace.json']
    })
    expect(planTopicDelivery(store, botMentionEvent)).toEqual([])

    // Idempotent clientMessageId returns the existing event without duplicating.
    const first = store.postEvent({
      topicId: topic.id,
      authorKind: 'bot',
      authorId: 'bot-coordinator',
      kind: 'note',
      digest: 'Idempotent update',
      body: 'Body v1',
      clientMessageId: 'msg-123'
    })
    const duplicate = store.postEvent({
      topicId: topic.id,
      authorKind: 'bot',
      authorId: 'bot-coordinator',
      kind: 'note',
      digest: 'Idempotent update',
      body: 'Body v1',
      clientMessageId: 'msg-123'
    })
    expect(duplicate.id).toBe(first.id)
    expect(duplicate.seq).toBe(first.seq)

    // listTopics reports unreadCount for the caller.
    const beforeRead = store.listTopics({ participantId: 'worker-local' })
    expect(beforeRead).toHaveLength(1)
    expect(beforeRead[0].unreadCount).toBe(4)

    // readEvents advances lastReadSeq and reduces unreadCount.
    const firstTwo = store.readEvents({
      topicId: topic.id,
      participantId: 'worker-local',
      limit: 2
    })
    expect(firstTwo.map((e) => e.seq)).toEqual([1, 2])
    expect(store.listTopics({ participantId: 'worker-local' })[0].unreadCount).toBe(2)

    const remaining = store.readEvents({
      topicId: topic.id,
      participantId: 'worker-local',
      sinceSeq: 2
    })
    expect(remaining.map((e) => e.seq)).toEqual([3, 4])
    expect(store.listTopics({ participantId: 'worker-local' })[0].unreadCount).toBe(0)

    // archiveTopic appends a summary event and marks status archived.
    const archived = store.archiveTopic({
      topicId: topic.id,
      summary: 'Rollout completed cleanly',
      authorId: 'bot-coordinator'
    })
    expect(archived.topic.status).toBe('archived')
    expect(archived.event.kind).toBe('summary')
    expect(archived.event.seq).toBe(5)
  })

  it('formats unread digest hints concisely', () => {
    expect(formatUnreadDigestHint(0, ['ignored'])).toBeNull()
    expect(formatUnreadDigestHint(1, ['Plan updated'])).toBe(
      'Topic has 1 unread event: Plan updated'
    )
    expect(formatUnreadDigestHint(3, ['One', 'Two', 'Three', 'Four'])).toBe(
      'Topic has 3 unread events: One | Two | Three'
    )
  })
})
