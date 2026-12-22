import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import Database from '../sqlite/sync-database'
import { CREATE_TOPIC_TABLES_SQL } from '../runtime/orchestration/db/schema/create-topic-tables-sql'
import type { TopicAuthor, TopicMemberRecord } from '../../shared/topics/topic-schema'
import { TopicStore } from './topic-store'
import { wakeTopicMembers as scheduleWake, retryTopicWake, type TopicWakeMail } from './topic-wake'

const OWNER: TopicAuthor = { kind: 'human', id: 'human:owner' }
const BOT: TopicAuthor = { kind: 'bot', id: 'bot-lead' }

describe('Topic wakes', () => {
  let db: Database.Database
  let store: TopicStore
  let topicId: string

  beforeEach(() => {
    vi.useFakeTimers()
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
    vi.useRealTimers()
    db.close()
  })

  async function wakeTopicMembers(...args: Parameters<typeof scheduleWake>) {
    const pending = scheduleWake(...args)
    await vi.advanceTimersByTimeAsync(500)
    return pending
  }

  const post = (author: TopicAuthor, mentions: string[] = []) =>
    store.postEvent(
      { topicId, kind: 'note', digest: `${author.id} says`, body: '', mentions },
      author
    ).event

  it('wakes only mentioned, wakeable members other than the author on their own host', async () => {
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
      { participantId: 'worker-far', woken: true },
      { participantId: 'worker-quiet', woken: false, reason: 'not-wakeable' }
    ])
    expect((await wakeTopicMembers(store, event, deliver)).wakes).toEqual([
      { participantId: 'worker-quiet', woken: false, reason: 'not-wakeable' }
    ])
    expect(woken).toEqual(['worker-a', 'worker-far'])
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

  it('shares a single window across RPC stores, carrying every incremental headline and charging one wake', async () => {
    const delivered: TopicWakeMail[] = []
    const pending = Array.from({ length: 16 }, (_, i) => {
      const event = store.postEvent(
        { topicId, kind: 'note', digest: `Update ${i}`, body: '', mentions: ['worker-a'] },
        BOT
      ).event
      return scheduleWake(new TopicStore(db), event, async (_, mail) => {
        delivered.push(mail)
        return true
      })
    })
    await vi.advanceTimersByTimeAsync(500)
    await Promise.all(pending)
    expect(delivered).toHaveLength(1)
    expect(delivered[0]?.body.match(/Update \d+/g)).toEqual(
      Array.from({ length: 16 }, (_, i) => `Update ${i}`)
    )
    expect(store.getTopic(topicId)?.wakesSpent).toBe(1)
    expect(store.getMember(topicId, 'worker-a')?.lastNotifiedSeq).toBe(16)
  })

  it('drops queued wakes on mute and keeps the member read-only until unmuted', async () => {
    const target = { topicId, participantId: 'worker-a' }
    const event = post(BOT, ['worker-a'])
    const delayed = scheduleWake(store, event, async () => true)
    store.setNotificationMode({ ...target, notificationMode: 'muted' })
    await vi.advanceTimersByTimeAsync(500)
    expect((await delayed).wakes).toEqual([
      { participantId: 'worker-a', woken: false, reason: 'muted' }
    ])
    expect(store.getTopic(topicId)?.wakesSpent).toBe(0)
    expect(() => post({ id: 'worker-a', kind: 'worker' })).toThrow('only read')
    expect(store.readEvents('worker-a', { topicId })).toEqual([event])
    store.setNotificationMode({ ...target, notificationMode: 'mentions' })
    expect(
      (await wakeTopicMembers(store, post(BOT, ['worker-a']), async () => true)).wakes[0]?.woken
    ).toBe(true)
  })

  it('does not redirect a queued wake to a replacement host or spend after archive', async () => {
    const first = scheduleWake(store, post(BOT, ['worker-far']), async () => true)
    store.addMember({
      topicId,
      participantId: 'worker-far',
      participantKind: 'worker',
      hostId: 'other',
      wakeable: true
    })
    await vi.advanceTimersByTimeAsync(500)
    expect((await first).wakes).toEqual([
      { participantId: 'worker-far', woken: false, reason: 'not-wakeable' }
    ])
    const second = scheduleWake(store, post(BOT, ['worker-a']), async () => true)
    store.archiveTopic({ topicId }, BOT)
    await vi.advanceTimersByTimeAsync(500)
    expect((await second).wakes).toEqual([
      { participantId: 'worker-a', woken: false, reason: 'archived' }
    ])
    expect(store.getTopic(topicId)?.wakesSpent).toBe(0)
  })

  it('refunds a late failure without resurrecting a muted member’s retry', async () => {
    const held = Promise.withResolvers<boolean>()
    const sending = scheduleWake(store, post(BOT, ['worker-far']), () => held.promise)
    await vi.advanceTimersByTimeAsync(500)
    store.setNotificationMode({ topicId, participantId: 'worker-far', notificationMode: 'muted' })
    held.resolve(false)
    expect((await sending).wakes).toEqual([
      { participantId: 'worker-far', woken: false, reason: 'unreachable' }
    ])
    expect(store.getMember(topicId, 'worker-far')?.pendingWake).toBeUndefined()
    expect(store.getTopic(topicId)?.wakesSpent).toBe(0)
  })

  it('retries only the pending remote batch, preserving its increment across reconnects', async () => {
    const target = { topicId, participantId: 'worker-far' }
    const deliver = async () => 'offline' as const
    const first = scheduleWake(store, post(BOT, ['worker-far']), deliver)
    const second = scheduleWake(store, post(BOT, ['worker-far']), deliver)
    await vi.advanceTimersByTimeAsync(500)
    await Promise.all([first, second])
    expect(store.getTopic(topicId)?.wakesSpent).toBe(0)
    const reopened = new TopicStore(db)
    expect(reopened.getMember(topicId, 'worker-far')).toMatchObject({
      lastNotifiedSeq: 0,
      pendingWake: { seq: 2, reason: 'offline' }
    })
    const bodies: string[] = []
    const retry = () =>
      retryTopicWake(reopened, target, async (_, mail) => {
        bodies.push(mail.body)
        return true
      })
    await Promise.all([retry(), retry()])
    expect(bodies).toEqual([expect.stringMatching(/#1 bot-lead[\s\S]*#2 bot-lead/)])
    expect(reopened.getTopic(topicId)?.wakesSpent).toBe(1)
    expect(reopened.getMember(topicId, 'worker-far')?.pendingWake).toBeUndefined()
    await expect(retry()).rejects.toThrow('No pending wake')
  })

  it('does not refund a late failure from a previous budget against a new owner turn', async () => {
    const held = Promise.withResolvers<boolean>()
    const before = scheduleWake(store, post(BOT, ['worker-a']), () => held.promise)
    await vi.advanceTimersByTimeAsync(500)
    await wakeTopicMembers(store, post(OWNER, ['worker-b']), async () => true)
    held.resolve(false)
    await before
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
    const sixtieth = scheduleWake(store, post(BOT, ['worker-a']), () => held.promise)
    await vi.advanceTimersByTimeAsync(500)
    const overlapping = await wakeTopicMembers(store, post(BOT, ['worker-b']), async () => true)
    expect(overlapping.paused).toBe(true)
    held.resolve(false)
    await sixtieth
    expect(store.getTopic(topicId)).toMatchObject({ wakesSpent: 59, wakesPaused: false })
    const next = await wakeTopicMembers(store, post(BOT, ['worker-b']), async () => true)
    expect(next).toEqual({ wakes: [{ participantId: 'worker-b', woken: true }], paused: false })
  })
})
