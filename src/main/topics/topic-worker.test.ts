import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { inProcessBotsDbWorkerClient } from '../bots/bot-work-worker.test-fixture'
import { closeBotsDbStores } from '../bots/db-worker/bots-db-worker-entry'
import Database from '../sqlite/sync-database'

it('keeps the creation identity, progress checkpoint and archive barrier across worker restarts', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'topic-worker-'))
  const path = join(dir, 'orchestration.db')
  const client = inProcessBotsDbWorkerClient()
  try {
    new Database(path).close()
    const topics = client.topics({ dbPath: path })
    const author = { kind: 'bot', id: 'lead' } as const
    const { id: topicId } = await topics.createTopic({ title: 'Release', ownerBotId: author.id })
    const uid = await topics.reserveItemCreation(topicId)
    closeBotsDbStores()
    expect(await topics.reserveItemCreation(topicId)).toBe(uid)
    await topics.setItemUid(topicId, uid)
    const post = {
      topicId,
      kind: 'artifact',
      digest: 'Bundle',
      body: 'private details',
      clientMessageId: 'build'
    } as const
    await topics.postEvent(post, author)
    await topics.progress.checkpoint(topicId, 1, 37)
    closeBotsDbStores()
    await expect(topics.archiveTopic({ topicId }, author)).rejects.toMatchObject({
      code: 'invalid_argument',
      data: { effectsApplied: false }
    })
    expect((await topics.postEvent(post, author)).inserted).toBe(false)
    expect(await topics.progress.pending(topicId, uid, 1)).toEqual([
      { seq: 1, after: 37, text: expect.stringContaining('Bundle') }
    ])
    await topics.progress.acknowledge(topicId, 1)
    const { event } = await topics.archiveTopic({ topicId }, author)
    expect(event.body).toContain('## Artifacts\n\n- #1 Bundle')
    expect(event.body).not.toContain('private details')
    closeBotsDbStores()
    await expect(topics.postEvent(post, author)).rejects.toMatchObject({ code: 'forbidden' })
  } finally {
    client.dispose()
    closeBotsDbStores()
    rmSync(dir, { recursive: true, force: true })
  }
})
