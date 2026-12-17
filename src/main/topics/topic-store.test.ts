import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import Database from '../sqlite/sync-database'
import { CREATE_TOPIC_TABLES_SQL } from '../runtime/orchestration/db/schema/create-topic-tables-sql'
import type { TopicAuthor } from '../../shared/topics/topic-schema'
import { TopicStore } from './topic-store'
import { wakeTopicMembers, type TopicWakeMail } from './topic-wake'

const OWNER = { kind: 'human', id: 'human:owner' } as const
const BOT = { kind: 'bot', id: 'bot-lead' } as const
const WORKER = { kind: 'worker', id: 'worker-a' } as const

describe('Topic posting, waking and reading', () => {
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

  const post = (author: TopicAuthor, mentions: string[] = []) =>
    store.postEvent(
      { topicId, kind: 'note', digest: `${author.id} says`, body: '', mentions },
      author
    )

  it('posts only as a member, to members, and never once archived', () => {
    expect(() => post({ kind: 'worker', id: 'stranger' })).toThrow('not a member')
    expect(() => post(OWNER, ['nobody'])).toThrow('Not members of this Topic: nobody')
    expect(() => post(WORKER, ['worker-b'])).toThrow('Workers cannot @-mention other workers')
    // A member added without saying so is not woken; the person never is.
    store.addMember({
      topicId,
      participantKind: 'bot',
      hostId: 'local',
      participantId: 'bot-quiet'
    })
    expect(store.getMember(topicId, 'bot-quiet')?.wakeable).toBe(false)
    expect(store.getMember(topicId, 'human:owner')?.wakeable).toBe(false)

    store.archiveTopic({ topicId, summary: 'Done' }, BOT)
    expect(() => post(OWNER)).toThrow('archived')
  })

  it('wakes only mentioned members, with at most 12 unread headlines, and keeps failures un-notified', async () => {
    const sent: { to: string; mail: TopicWakeMail }[] = []
    const deliver = async (member: { participantId: string }, mail: TopicWakeMail) => {
      sent.push({ to: member.participantId, mail })
      return member.participantId !== 'worker-b'
    }
    for (let i = 0; i < 14; i += 1) {
      await wakeTopicMembers(store, post(BOT), deliver)
    }
    expect(sent).toEqual([])

    const ask = post(OWNER, ['worker-a', 'worker-b'])
    const { wakes } = await wakeTopicMembers(store, ask, deliver)
    expect(wakes).toEqual([
      { participantId: 'worker-a', woken: true },
      { participantId: 'worker-b', woken: false, reason: 'unreachable' }
    ])
    const body = sent[0]!.mail.body
    expect(body).toContain('Unread before this (14):')
    expect(body).toContain('… 2 earlier not shown')
    expect(body.match(/^- #/gm)).toHaveLength(12)
    expect(body).toContain(`orca topic read ${topicId} --participant worker-a`)
    expect(store.getMember(topicId, 'worker-a')?.lastNotifiedSeq).toBe(ask.seq)
    expect(store.getMember(topicId, 'worker-b')?.lastNotifiedSeq).toBe(0)
    // The failed wake was refunded.
    expect(store.getTopic(topicId)?.wakesSpent).toBe(1)
  })

  it('pauses after 60 wakes until the person posts again', async () => {
    const deliver = async () => true
    let spent = 0
    for (;;) {
      const { wakes, paused } = await wakeTopicMembers(store, post(BOT, ['worker-a']), deliver)
      if (paused) {
        expect(wakes).toEqual([{ participantId: 'worker-a', woken: false, reason: 'paused' }])
        break
      }
      spent += 1
    }
    expect(spent).toBe(60)
    expect(store.getTopic(topicId)?.wakesPaused).toBe(true)

    const resumed = await wakeTopicMembers(store, post(OWNER, ['worker-a']), deliver)
    expect(resumed).toEqual({ wakes: [{ participantId: 'worker-a', woken: true }], paused: false })
  })

  it('reads from the reader’s position a page at a time and counts the person’s unread', () => {
    for (let i = 0; i < 60; i += 1) {
      post(BOT)
    }
    expect(store.listTopics()[0]?.unreadCount).toBe(60)
    expect(() => store.readEvents({ topicId, participantId: 'stranger' })).toThrow('not a member')

    const page = store.readEvents({ topicId, participantId: 'human:owner' })
    expect(page.map((e) => e.seq)).toEqual(Array.from({ length: 50 }, (_, i) => i + 1))
    expect(store.listTopics()[0]?.unreadCount).toBe(10)
    const rest = store.readEvents({ topicId, participantId: 'human:owner' })
    expect(rest.map((e) => e.seq)).toEqual(Array.from({ length: 10 }, (_, i) => i + 51))
    expect(store.readEvents({ topicId, participantId: 'human:owner' })).toEqual([])
  })
})
