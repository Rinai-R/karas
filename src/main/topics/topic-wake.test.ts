import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import Database from '../sqlite/sync-database'
import { CREATE_TOPIC_TABLES_SQL } from '../runtime/orchestration/db/schema/create-topic-tables-sql'
import type { TopicAuthor, TopicMemberRecord } from '../../shared/topics/topic-schema'
import { TopicStore } from './topic-store'
import { wakeTopicMembers, type TopicWakeMail } from './topic-wake'

const OWNER: TopicAuthor = { kind: 'human', id: 'human:owner' }
const BOT: TopicAuthor = { kind: 'bot', id: 'bot-lead' }

describe('Topic wakes', () => {
  let db: Database.Database
  let store: TopicStore
  let topicId: string

  beforeEach(() => {
    db = new Database(':memory:')
    db.exec('PRAGMA foreign_keys = ON;')
    db.exec(CREATE_TOPIC_TABLES_SQL)
    store = new TopicStore(db)
    topicId = store.createTopic({ ownerBotId: BOT.id, title: 'Release' }).id
    const add = (participantId: string, hostId: string, wakeable: boolean) =>
      store.addMember({ topicId, participantKind: 'worker', hostId, participantId, wakeable })
    add('worker-a', 'local', true)
    add('worker-b', 'local', true)
    add('worker-far', 'linux-ci', true)
    add('worker-quiet', 'local', false)
  })

  afterEach(() => {
    db.close()
  })

  const post = (author: TopicAuthor, mentions: string[] = []) =>
    store.postEvent(
      { topicId, kind: 'note', digest: `${author.id} says`, body: '', mentions },
      author
    ).event

  it('wakes only mentioned, wakeable, local members other than the author', async () => {
    const woken: string[] = []
    const deliver = async (member: TopicMemberRecord) => {
      woken.push(member.participantId)
      return true
    }
    expect(await wakeTopicMembers(store, post(BOT), deliver)).toEqual({ wakes: [], paused: false })

    const event = post(BOT, ['worker-a', 'worker-far', 'worker-quiet', 'bot-lead'])
    const { wakes } = await wakeTopicMembers(store, event, deliver)
    expect(wakes).toEqual([
      { participantId: 'worker-a', woken: true },
      { participantId: 'worker-far', woken: false, reason: 'remote-host' },
      { participantId: 'worker-quiet', woken: false, reason: 'not-wakeable' }
    ])
    expect(woken).toEqual(['worker-a'])
    // Running the same post again wakes nobody it already woke.
    expect((await wakeTopicMembers(store, event, deliver)).wakes).toEqual([
      { participantId: 'worker-far', woken: false, reason: 'remote-host' },
      { participantId: 'worker-quiet', woken: false, reason: 'not-wakeable' }
    ])
    expect(woken).toEqual(['worker-a'])
  })

  it('carries at most 12 unread headlines and keeps failures un-notified and refunded', async () => {
    const sent: TopicWakeMail[] = []
    const deliver = async (member: TopicMemberRecord, mail: TopicWakeMail) => {
      sent.push(mail)
      return member.participantId !== 'worker-b'
    }
    for (let i = 0; i < 14; i += 1) {
      post(BOT)
    }
    const ask = post(OWNER, ['worker-a', 'worker-b'])
    const { wakes } = await wakeTopicMembers(store, ask, deliver)
    expect(wakes).toEqual([
      { participantId: 'worker-a', woken: true },
      { participantId: 'worker-b', woken: false, reason: 'unreachable' }
    ])
    const body = sent[0]!.body
    expect(body).toContain('Unread before this (14):')
    expect(body).toContain('… 2 earlier not shown')
    expect(body.match(/^- #/gm)).toHaveLength(12)
    expect(store.getMember(topicId, 'worker-a')?.lastNotifiedSeq).toBe(ask.seq)
    expect(store.getMember(topicId, 'worker-b')?.lastNotifiedSeq).toBe(0)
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

  it('lifts a pause set while the 60th wake was in flight, once that wake fails', async () => {
    for (let i = 0; i < 59; i += 1) {
      await wakeTopicMembers(store, post(BOT, ['worker-a']), async () => true)
    }
    const held = Promise.withResolvers<boolean>()
    const sixtieth = wakeTopicMembers(store, post(BOT, ['worker-a']), () => held.promise)
    const overlapping = await wakeTopicMembers(store, post(BOT, ['worker-b']), async () => true)
    expect(overlapping.paused).toBe(true)
    held.resolve(false)
    await sixtieth
    expect(store.getTopic(topicId)).toMatchObject({ wakesSpent: 59, wakesPaused: false })
    const next = await wakeTopicMembers(store, post(BOT, ['worker-b']), async () => true)
    expect(next).toEqual({ wakes: [{ participantId: 'worker-b', woken: true }], paused: false })
  })
})
