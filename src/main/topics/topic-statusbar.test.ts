import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import Database from '../sqlite/sync-database'
import { createTopicTables } from '../runtime/orchestration/db/schema/create-topic-tables-sql'
import type { TopicAuthor, TopicEventKind } from '../../shared/topics/topic-schema'
import { TopicStore } from './topic-store'
import { TopicStatusbar } from './topic-statusbar'

const BOT: TopicAuthor = { kind: 'bot', id: 'bot-lead' }
const OTHER: TopicAuthor = { kind: 'worker', id: 'worker-b' }
const ME = 'worker-a'

describe('Topic status notes', () => {
  let db: Database.Database
  let store: TopicStore
  let bar: TopicStatusbar
  let topicId: string

  const post = (kind: TopicEventKind = 'note', mentions: string[] = []) =>
    store.postEvent(
      { topicId, kind, digest: `${kind} ${mentions.join(',')}`, body: '', mentions },
      OTHER
    )

  /** Takes the note due now, as an agent taking it would. */
  const take = async () => {
    const note = await bar.note(ME)
    note?.commit()
    return note?.text ?? null
  }

  beforeEach(() => {
    db = new Database(':memory:')
    db.exec('PRAGMA foreign_keys = ON;')
    createTopicTables(db)
    store = new TopicStore(db)
    bar = new TopicStatusbar(() => store)
    topicId = store.createTopic({ ownerBotId: BOT.id, title: 'Release' }).id
    for (const id of [ME, OTHER.id]) {
      store.addMember({ topicId, participantKind: 'worker', hostId: 'local', participantId: id })
    }
  })

  afterEach(() => {
    db.close()
  })

  it('introduces a new Topic once, then says nothing while nothing changes', async () => {
    const first = await take()
    expect(first).toContain('# Release')
    expect(first).toContain('karas topic post')
    expect(await take()).toBeNull()
    bar.personSpoke(ME)
    expect(await take()).toBeNull()
  })

  it('tells ordinary posts once per turn of its person, and what concerns it at once', async () => {
    await take()
    post()
    // The introduction was this turn's note.
    expect(await take()).toBeNull()
    bar.personSpoke(ME)
    expect(await take()).toContain('1 new')
    post()
    // Same turn: the ordinary post waits.
    expect(await take()).toBeNull()
    post('decision')
    expect(await take()).toMatch(/2 new, 1 for you[\s\S]*#\d+ decision/)
    post('note', [ME])
    expect(await take()).toContain('@you')
    post()
    bar.personSpoke(ME)
    expect(await take()).toContain('1 new')
  })

  it('never repeats what the member read itself, and repeats how Topics work after compaction', async () => {
    await take()
    post()
    store.readEvents(ME, { topicId })
    bar.personSpoke(ME)
    expect(await take()).toBeNull()
    post()
    bar.forgot(ME)
    expect(await take()).toContain('karas topic post')
  })

  it('keeps muted mentions out of agent context without hiding them on explicit reads', async () => {
    store.setNotificationMode({ topicId, participantId: ME, notificationMode: 'muted' })
    post('question', [ME])
    expect(await take()).toBeNull()
    expect(store.readEvents(ME, { topicId })[0]?.mentions).toEqual([ME])
  })

  it('names at most eight posts and points at the rest', async () => {
    await take()
    for (let i = 0; i < 12; i += 1) {
      post()
    }
    bar.personSpoke(ME)
    const note = (await take())!
    expect(note.match(/^ {2}- #/gm)).toHaveLength(8)
    expect(note).toContain(`(4 more: karas topic read ${topicId})`)
  })

  it('keeps a note it was not given: nothing is marked told until commit', async () => {
    await take()
    post('decision')
    expect(await bar.note(ME)).not.toBeNull()
    expect((await bar.note(ME))?.text).toContain('decision')
  })
})
