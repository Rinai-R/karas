import { describe, expect, it, onTestFinished, vi } from 'vitest'
import type { TopicPostInput } from '../../../../../shared/topics/topic-schema'
import { BotItemsStore } from '../../../../bots/bot-items-store'
import Database from '../../../../sqlite/sync-database'
import { TopicStore } from '../../../../topics/topic-store'
import { CREATE_TOPIC_TABLES_SQL } from '../../../orchestration/db/schema/create-topic-tables-sql'
import type { RpcContext } from '../../core'
import { TOPIC_RPC_METHODS } from './topic-methods'
import {
  getTopicItem,
  linkTopicItem,
  syncTopicItem,
  type TopicItemRuntime,
  type TopicItemStore
} from './topic-items'

const bot = { id: 'lead', chatSessionId: 'home' }
const author = { kind: 'bot', id: bot.id } as const
const actor = { kind: 'bot', botId: bot.id, chatId: 'root' } as const

function fixture() {
  const db = new Database(':memory:')
  onTestFinished(() => db.close())
  db.exec('PRAGMA foreign_keys = ON')
  db.exec(CREATE_TOPIC_TABLES_SQL)
  const topics = new TopicStore(db)
  const topic = topics.createTopic({ ownerBotId: bot.id, title: 'Release' })
  const topicId = topic.id
  const items = BotItemsStore.open(':memory:')
  onTestFinished(() => items.dispose())
  const remote: TopicItemStore = {
    add: async (...args) => items.add(...args),
    get: async (uid) => items.get(uid),
    byNumber: async (number) => items.byNumber(number),
    events: async (...args) => items.events(...args),
    comment: async (...args) => items.comment(...args)
  }
  const runtime: TopicItemRuntime = {
    bots: { assertEnabled: vi.fn(), list: () => [bot] },
    botItems: {
      store: () => remote,
      chatRootOf: (id) => (id === bot.chatSessionId ? 'root' : id),
      chatSource: () => ({ kind: 'home', title: 'Home Chat' }),
      changed: vi.fn(),
      numbers: { saw: vi.fn() }
    }
  }
  const create = () => linkTopicItem(runtime, topics, { topicId, action: 'create' })
  const link = (itemUid: string) =>
    linkTopicItem(runtime, topics, { topicId, action: 'link', itemUid })
  const post = (
    fields: Pick<
      TopicPostInput,
      'kind' | 'digest' | 'resolvesSeq' | 'artifacts' | 'clientMessageId'
    >
  ) => topics.postEvent({ topicId, body: 'Private discussion', ...fields }, author).event
  const otherItem = (ownerBotId = bot.id, madeBy?: { botId: string; chatId: string }) =>
    items.add(
      {
        ownerBotId,
        chatId: 'side',
        source: { kind: 'chat', title: null },
        title: 'Another task',
        madeBy,
        status: 'working',
        links: []
      },
      { kind: 'bot', botId: ownerBotId, chatId: 'side' }
    ).uid
  const comments = (uid: string) => items.events(uid, 0, 100).filter((e) => e.kind === 'commented')
  const archive = async () => {
    const method = TOPIC_RPC_METHODS.find((entry) => entry.name === 'topic.archive')!
    const runtimeWithTopics = {
      ...runtime,
      getTopicStore: () => topics,
      verifyOrchestrationCompatibilityCaller: () => null
    }
    // oxlint-disable-next-line typescript/consistent-type-assertions -- SAFETY: exercise the desktop archive handler with its Topic and Item stores only.
    const ctx = { runtime: runtimeWithTopics, caller: { kind: 'desktop' } } as unknown as RpcContext
    return method.handler({ topicId }, ctx)
  }
  return {
    db,
    topics,
    topicId,
    items,
    remote,
    runtime,
    create,
    link,
    post,
    otherItem,
    comments,
    archive
  }
}

describe('Topic Item links', () => {
  it('creates once in the owning bot’s Home Chat and resolves a number to a stable uid', async () => {
    const f = fixture()
    const [first, retry] = await Promise.all([f.create(), f.create()])
    const uid = first.item!.uid
    expect(retry.item).toEqual({ uid, title: 'Release', number: 1, status: 'planned' })
    expect(f.items.newestNumber()).toBe(1)
    expect(f.items.get(uid)).toMatchObject({ ownerBotId: bot.id, chatId: 'root' })
    const unlinked = await linkTopicItem(f.runtime, f.topics, {
      topicId: f.topicId,
      action: 'unlink'
    })
    expect(unlinked.topic.itemUid).toBeUndefined()
    const linked = await f.link('1')
    expect(linked.topic.itemUid).toBe(uid)
    f.items.set(uid, { status: 'working' }, actor)
    expect(await getTopicItem(f.runtime, linked.topic)).toEqual({
      ...first.item,
      status: 'working'
    })
  })

  it('recovers the committed Item across a failed read and a reopened Topic store', async () => {
    const f = fixture()
    vi.spyOn(f.remote, 'add').mockImplementationOnce(async (...args) => {
      const made = f.items.add(...args)
      vi.spyOn(f.remote, 'get').mockRejectedValueOnce(new Error('Read failed'))
      return made
    })
    await expect(f.create()).rejects.toThrow('Read failed')
    await expect(f.archive()).rejects.toThrow('Retry creation')
    const recovered = await linkTopicItem(f.runtime, new TopicStore(f.db), {
      topicId: f.topicId,
      action: 'create'
    })
    expect(recovered.item?.number).toBe(1)
    expect(f.items.newestNumber()).toBe(1)
    expect(recovered.topic.itemUid).toBe(f.items.byNumber(1)?.uid)
  })

  it('finishes an in-flight creation before archiving', async () => {
    const f = fixture()
    const started = Promise.withResolvers<void>()
    const finish = Promise.withResolvers<void>()
    vi.spyOn(f.remote, 'add').mockImplementationOnce(async (...args) => {
      started.resolve()
      await finish.promise
      return f.items.add(...args)
    })
    const creating = f.create()
    await started.promise
    const closing = f.archive()
    finish.resolve()
    const [created, closed] = await Promise.all([creating, closing])
    expect(closed.topic).toMatchObject({ status: 'archived', itemUid: created.item!.uid })
    expect(f.items.newestNumber()).toBe(1)
  })

  it('prevents a maker from leaking progress across a reassignment but permits deliberate comments', async () => {
    const f = fixture()
    const uid = f.otherItem('other', { botId: actor.botId, chatId: actor.chatId })
    const move = (botId: string) =>
      f.items.reassign(
        uid,
        {
          kind: 'bot',
          botId,
          name: botId,
          chatId: `${botId}-home`,
          source: { kind: 'home', title: null }
        },
        { kind: 'owner' }
      )
    move(bot.id)
    await f.link(uid)
    const event = f.post({ kind: 'artifact', digest: 'Build', artifacts: ['private/build.zip'] })
    vi.spyOn(f.remote, 'comment').mockImplementationOnce(async (...args) => {
      move('other')
      return f.items.comment(...args)
    })
    await expect(syncTopicItem(f.runtime, f.topics, event)).rejects.toMatchObject({
      code: 'not_owner'
    })
    f.items.comment(uid, 'Direct comment', actor)
    expect(f.comments(uid).map(({ data }) => data.text)).toEqual(['Direct comment'])
  })

  it('rolls back the post and cursor when progress cannot be enqueued', async () => {
    const f = fixture()
    const uid = (await f.create()).item!.uid
    f.db.exec(`CREATE TEMP TRIGGER refuse_progress BEFORE INSERT ON topic_item_progress
      BEGIN SELECT RAISE(ABORT, 'Queue unavailable'); END`)
    const input = { kind: 'artifact', digest: 'Publish', clientMessageId: 'retry' } as const
    expect(() => f.post(input)).toThrow('Queue unavailable')
    expect(f.topics.getMember(f.topicId, bot.id)?.lastReadSeq).toBe(0)
    f.db.exec('DROP TRIGGER refuse_progress')
    await syncTopicItem(f.runtime, f.topics, f.post(input))
    expect(f.comments(uid).map(({ data }) => data.text)).toEqual([
      expect.stringContaining('#1 · Artifact — Publish')
    ])
  })

  it('a standalone decision drains earlier progress without recording itself', async () => {
    const f = fixture()
    const uid = (await f.create()).item!.uid
    const event = f.post({ kind: 'artifact', digest: 'Saved artifact' })
    vi.spyOn(f.remote, 'comment').mockRejectedValueOnce(new Error('Offline'))
    await expect(syncTopicItem(f.runtime, f.topics, event)).rejects.toThrow('Offline')
    await syncTopicItem(f.runtime, f.topics, f.post({ kind: 'decision', digest: 'Unrelated' }))
    expect(f.comments(uid).map(({ data }) => data.text)).toEqual([
      expect.stringContaining('Saved artifact')
    ])
  })

  it('leaves the Topic recoverable while delivery fails and drains on archive retry', async () => {
    const f = fixture()
    const uid = (await f.create()).item!.uid
    const event = f.post({ kind: 'artifact', digest: 'Publish', clientMessageId: 'release' })
    vi.spyOn(f.remote, 'comment')
      .mockRejectedValueOnce(new Error('Offline'))
      .mockRejectedValueOnce(new Error('Offline'))
    await expect(syncTopicItem(f.runtime, f.topics, event)).rejects.toThrow('Offline')
    await expect(f.archive()).rejects.toThrow()
    expect(f.topics.getTopic(f.topicId)?.status).toBe('active')
    expect((await f.archive()).topic.status).toBe('archived')
    expect(f.comments(uid).map(({ data }) => data.text)).toEqual([
      expect.stringContaining('Publish')
    ])
  })

  it('keeps a post that arrives while archive is draining available for the next retry', async () => {
    const f = fixture()
    const uid = (await f.create()).item!.uid
    f.post({ kind: 'artifact', digest: 'First' })
    vi.spyOn(f.remote, 'comment').mockImplementationOnce(async (...args) => {
      f.post({ kind: 'artifact', digest: 'Second' })
      return f.items.comment(...args)
    })
    await expect(f.archive()).rejects.toMatchObject({ code: 'invalid_argument' })
    expect((await f.archive()).topic.status).toBe('archived')
    expect(f.comments(uid).map(({ data }) => data.text)).toEqual([
      expect.stringContaining('First'),
      expect.stringContaining('Second')
    ])
  })

  it('does not carry pending progress across unlink and relink of the very same Item', async () => {
    const f = fixture()
    const uid = (await f.create()).item!.uid
    const event = f.post({ kind: 'artifact', digest: 'Withdrawn' })
    vi.spyOn(f.remote, 'comment').mockRejectedValueOnce(new Error('Offline'))
    await expect(syncTopicItem(f.runtime, f.topics, event)).rejects.toThrow('Offline')
    await linkTopicItem(f.runtime, f.topics, { topicId: f.topicId, action: 'unlink' })
    await f.link(uid)
    await syncTopicItem(f.runtime, f.topics, f.post({ kind: 'artifact', digest: 'Current' }))
    expect(f.comments(uid).map(({ data }) => data.text)).toEqual([
      expect.stringContaining('Current')
    ])
  })

  it('never exposes another bot’s Item or sends progress to it after reassignment', async () => {
    const f = fixture()
    const { topic, item } = await f.create()
    const uid = item!.uid
    await expect(f.link(f.otherItem('other'))).rejects.toMatchObject({ code: 'not_found' })
    expect(f.topics.getTopic(f.topicId)?.itemUid).toBe(uid)
    const event = f.post({ kind: 'artifact', digest: 'Private build' })
    f.items.reassign(
      uid,
      {
        kind: 'bot',
        botId: 'other',
        name: 'Other',
        chatId: 'other-home',
        source: { kind: 'home', title: null }
      },
      actor
    )
    expect(await getTopicItem(f.runtime, topic)).toBeUndefined()
    await expect(syncTopicItem(f.runtime, f.topics, event)).rejects.toMatchObject({
      code: 'not_found'
    })
    expect(f.comments(uid)).toEqual([])
  })

  it('rejects a reassignment between resolving the Item and appending its progress', async () => {
    const f = fixture()
    const uid = (await f.create()).item!.uid
    const event = f.post({ kind: 'artifact', digest: 'Build' })
    vi.spyOn(f.remote, 'comment').mockImplementationOnce(async (...args) => {
      f.items.reassign(
        uid,
        {
          kind: 'bot',
          botId: 'other',
          name: 'Other',
          chatId: 'other-home',
          source: { kind: 'home', title: null }
        },
        actor
      )
      return f.items.comment(...args)
    })
    await expect(syncTopicItem(f.runtime, f.topics, event)).rejects.toMatchObject({
      code: 'not_owner'
    })
    expect(f.comments(uid)).toEqual([])
  })

  it('records only settled questions and artifacts without waking the chat or answering an open ask', async () => {
    const f = fixture()
    const uid = (await f.create()).item!.uid
    f.items.set(
      uid,
      { status: 'needs_you', ask: { questions: [{ prompt: 'Publish?', options: [] }] } },
      actor
    )
    const question = f.post({ kind: 'question', digest: 'Which format?' })
    const events = [
      question,
      f.post({ kind: 'note', digest: 'Discussion', artifacts: ['chat.log'] }),
      f.post({ kind: 'decision', digest: 'No question settled' }),
      f.post({ kind: 'decision', digest: 'Use JSON', resolvesSeq: question.seq }),
      f.post({ kind: 'artifact', digest: 'Report\n ready', artifacts: ['reports/result.json'] })
    ]
    for (const event of events) {
      await syncTopicItem(f.runtime, f.topics, event)
    }
    expect(f.comments(uid).map(({ data }) => data.text)).toEqual([
      'Publish?',
      `Topic “Release” ${f.topicId.slice(-12)}#4 · Decision on #1 — Use JSON`,
      `Topic “Release” ${f.topicId.slice(-12)}#5 · Artifact — Report ready · reports/result.json`
    ])
    expect(f.items.get(uid)?.status).toBe('needs_you')
    expect(f.items.owedMail(0).mails).toEqual([])
  })

  it('recovers a missing acknowledgement across retries even after another page of Item activity', async () => {
    const f = fixture()
    const uid = (await f.create()).item!.uid
    const input = { kind: 'artifact', digest: 'Bundle', clientMessageId: 'build' } as const
    const event = f.post(input)
    vi.spyOn(f.remote, 'comment').mockImplementationOnce(async (...args) => {
      for (let i = 0; i < 51; i++) {
        f.items.comment(uid, `Update ${i}`, actor)
      }
      f.items.comment(...args)
      throw new Error('Lost reply')
    })
    await expect(syncTopicItem(f.runtime, f.topics, event)).rejects.toThrow('Lost reply')
    const stored = f.post({ ...input, digest: 'Edited retry' })
    const reopened = new TopicStore(f.db)
    await Promise.all([
      syncTopicItem(f.runtime, reopened, stored),
      syncTopicItem(f.runtime, f.topics, stored)
    ])
    const notes = f
      .comments(uid)
      .map(({ data }) => data.text)
      .filter((text) => String(text).startsWith('Topic '))
    expect(notes).toEqual([`Topic “Release” ${f.topicId.slice(-12)}#1 · Artifact — Bundle`])
  })

  it('retries a failed write in order with the next post and never replays progress to a replacement link', async () => {
    const f = fixture()
    const unlinked = f.post({ kind: 'artifact', digest: 'Before linking' })
    const uid = (await f.create()).item!.uid
    const failed = f.post({ kind: 'artifact', digest: 'First' })
    vi.spyOn(f.remote, 'comment').mockRejectedValueOnce(new Error('Unavailable'))
    await expect(syncTopicItem(f.runtime, f.topics, failed)).rejects.toThrow('Unavailable')
    const next = f.post({ kind: 'artifact', digest: 'Second' })
    await syncTopicItem(f.runtime, f.topics, next)
    const pending = f.post({ kind: 'artifact', digest: 'For the old Item' })
    const replacement = f.otherItem()
    await f.link(replacement)
    for (const event of [unlinked, failed, next, pending]) {
      await syncTopicItem(f.runtime, f.topics, event)
    }
    expect(f.comments(uid).map(({ data }) => data.text)).toEqual([
      `Topic “Release” ${f.topicId.slice(-12)}#2 · Artifact — First`,
      `Topic “Release” ${f.topicId.slice(-12)}#3 · Artifact — Second`
    ])
    expect(f.comments(replacement)).toEqual([])
  })
})
