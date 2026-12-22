import type { Bot } from '../../../../../shared/bot-types'
import { BOT_ITEM_LIMITS } from '../../../../../shared/bots/bot-items'
import { runKeyedSerializedOperation } from '../../../../../shared/concurrency/keyed-serialized-operations'
import { ellipsizeCodeUnits } from '../../../../../shared/text/surrogate-safe-text-slice'
import type {
  TopicArchiveInput,
  TopicAuthor,
  TopicEventRecord,
  TopicGetResult,
  TopicItemLinkInput,
  TopicLinkedItem,
  TopicRecord
} from '../../../../../shared/topics/topic-schema'
import type { BotItemNumbers } from '../../../../bots/bot-item-numbers'
import type { BotItemsRemote } from '../../../../bots/bot-items-ops'
import type { BotItemsHost } from '../../../../bots/bot-items-runtime'
import type { BotItemRecord } from '../../../../bots/bot-items-schema'
import type { TopicAccess } from '../../../../topics/topic-ops'
import { OrchestrationError } from '../../../orchestration/orchestration-error'

export type TopicItemStore = Pick<BotItemsRemote, 'get' | 'byNumber' | 'add' | 'events' | 'comment'>

export type TopicItemRuntime = {
  bots: {
    assertEnabled(): void
    list(): readonly Pick<Bot, 'id' | 'chatSessionId'>[]
  }
  botItems: Pick<BotItemsHost, 'chatRootOf' | 'chatSource' | 'changed'> & {
    numbers: Pick<BotItemNumbers, 'saw'>
    store(): TopicItemStore
  }
}

// A relink waits for any in-flight comment, and concurrent retries see its acknowledgement.
const operations = new Map<string, Promise<void>>()

function linkedItem(item: BotItemRecord): TopicLinkedItem {
  const { uid, number, title, status } = item
  return { uid, number, title, status }
}

export async function getTopicItem(
  runtime: TopicItemRuntime,
  topic: TopicRecord
): Promise<TopicLinkedItem | undefined> {
  if (!topic.itemUid) {
    return undefined
  }
  const item = await runtime.botItems.store().get(topic.itemUid)
  return item?.ownerBotId === topic.ownerBotId ? linkedItem(item) : undefined
}

/** Resolve a person's selection once. Only the canonical uid is kept on the Topic. */
export async function requireTopicItem(
  runtime: TopicItemRuntime,
  ownerBotId: string,
  ref: string
): Promise<TopicLinkedItem> {
  runtime.bots.assertEnabled()
  const items = runtime.botItems.store()
  const key = ref.trim()
  const number = /^#?(\d+)$/.exec(key)
  const item = number ? await items.byNumber(Number(number[1])) : await items.get(key)
  if (!item || item.ownerBotId !== ownerBotId) {
    throw new OrchestrationError('not_found', 'No such Item for this Topic’s bot.', {
      effectsApplied: false
    })
  }
  return linkedItem(item)
}

async function createTopicItem(
  runtime: TopicItemRuntime,
  store: TopicAccess,
  topic: TopicRecord
): Promise<TopicLinkedItem> {
  runtime.bots.assertEnabled()
  const bot = runtime.bots.list().find(({ id }) => id === topic.ownerBotId)
  if (!bot?.chatSessionId) {
    throw new OrchestrationError(
      'invalid_argument',
      'Open the bot’s Home Chat before creating an Item.',
      {
        effectsApplied: false
      }
    )
  }
  const host = runtime.botItems
  const chatId = host.chatRootOf(bot.chatSessionId)
  const items = host.store()
  const uid = await store.reserveItemCreation(topic.id)
  let item = await items.get(uid)
  if (!item) {
    await items.add(
      {
        uid,
        ownerBotId: bot.id,
        chatId,
        source: host.chatSource(bot, chatId, (id) => host.chatRootOf(id), null),
        title: ellipsizeCodeUnits(
          topic.title.trim().replace(/\s+/g, ' '),
          BOT_ITEM_LIMITS.title - 1
        ),
        description: `Topic ${topic.id}`,
        status: 'planned',
        links: []
      },
      { kind: 'bot', botId: bot.id, chatId }
    )
    item = await items.get(uid)
  }
  if (!item || item.ownerBotId !== bot.id) {
    throw new OrchestrationError(
      'not_found',
      'The new Item is no longer available to this Topic.',
      {
        effectsApplied: true
      }
    )
  }
  host.numbers.saw(item.number)
  host.changed([item])
  return linkedItem(item)
}

export function linkTopicItem(
  runtime: TopicItemRuntime,
  store: TopicAccess,
  params: TopicItemLinkInput
): Promise<TopicGetResult> {
  return runKeyedSerializedOperation(operations, params.topicId, async () => {
    const topic = await store.getTopic(params.topicId)
    if (!topic) {
      throw new OrchestrationError('not_found', 'No such Topic on this computer.', {
        effectsApplied: false
      })
    }
    if (topic.status === 'archived') {
      throw new OrchestrationError('invalid_argument', 'This Topic is archived.', {
        effectsApplied: false
      })
    }
    let item: TopicLinkedItem | undefined
    if (params.action === 'link') {
      item = await requireTopicItem(runtime, topic.ownerBotId, params.itemUid)
    } else if (params.action === 'create') {
      item = topic.itemUid
        ? await requireTopicItem(runtime, topic.ownerBotId, topic.itemUid)
        : await createTopicItem(runtime, store, topic)
    }
    return {
      topic:
        item && topic.itemUid === item.uid ? topic : await store.setItemUid(topic.id, item?.uid),
      members: await store.listMembers(topic.id),
      ...(item && { item })
    }
  })
}

async function alreadyRecorded(
  items: TopicItemStore,
  uid: string,
  owner: string,
  text: string,
  after: number,
  through: number
): Promise<boolean> {
  while (after < through) {
    const page = await items.events(uid, after, 50)
    if (
      page.some(
        ({ kind, actor, data }) =>
          kind === 'commented' &&
          actor.kind === 'bot' &&
          actor.botId === owner &&
          data.text === text
      )
    ) {
      return true
    }
    const last = page.at(-1)
    if (!last) {
      break
    }
    after = last.id
  }
  return false
}

async function drainProgress(
  runtime: TopicItemRuntime,
  store: TopicAccess,
  topicId: string,
  through: number
) {
  const topic = await store.getTopic(topicId)
  const uid = topic?.itemUid
  if (!topic || !uid) {
    return
  }
  const pending = await store.progress.pending(topicId, uid, through)
  for (const { seq, text, after } of pending) {
    const items = runtime.botItems.store()
    const item = await items.get(uid)
    if (!item || item.ownerBotId !== topic.ownerBotId) {
      throw new OrchestrationError('not_found', 'The linked Item is unavailable to this Topic.', {
        effectsApplied: true
      })
    }
    if (after === null && !(await store.progress.checkpoint(topicId, seq, item.lastEventId))) {
      return
    }
    if (
      after === null ||
      !(await alreadyRecorded(items, uid, topic.ownerBotId, text, after, item.lastEventId))
    ) {
      await items.comment(
        uid,
        text,
        { kind: 'bot', botId: topic.ownerBotId, chatId: item.chatId },
        undefined,
        undefined,
        topic.ownerBotId
      )
    }
    await store.progress.acknowledge(topicId, seq)
    runtime.botItems.changed([item])
  }
}

export async function syncTopicItem(
  runtime: TopicItemRuntime,
  store: TopicAccess,
  event: TopicEventRecord
): Promise<void> {
  if (event.kind === 'artifact' || event.kind === 'decision') {
    await runKeyedSerializedOperation(operations, event.topicId, () =>
      drainProgress(runtime, store, event.topicId, event.seq)
    )
  }
}

export function archiveWithProgress(
  runtime: TopicItemRuntime,
  store: TopicAccess,
  input: TopicArchiveInput,
  author: TopicAuthor
) {
  return runKeyedSerializedOperation(operations, input.topicId, async () => {
    await drainProgress(runtime, store, input.topicId, Number.MAX_SAFE_INTEGER)
    return store.archiveTopic(input, author)
  })
}
