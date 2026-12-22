import type { Bot } from '../../../../../shared/bot-types'
import { BOT_ITEM_LIMITS } from '../../../../../shared/bots/bot-items'
import { runKeyedSerializedOperation } from '../../../../../shared/concurrency/keyed-serialized-operations'
import { ellipsizeCodeUnits } from '../../../../../shared/text/surrogate-safe-text-slice'
import type {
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
import {
  deliverTopicItemProgress,
  isTopicItemProgress
} from '../../../../topics/topic-items-progress'
import type { TopicStore } from '../../../../topics/topic-store'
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
  const { uid } = await items.add(
    {
      ownerBotId: bot.id,
      chatId,
      source: host.chatSource(bot, chatId, (id) => host.chatRootOf(id), null),
      title: ellipsizeCodeUnits(topic.title.trim().replace(/\s+/g, ' '), BOT_ITEM_LIMITS.title - 1),
      description: `Topic ${topic.id}`,
      status: 'planned',
      links: []
    },
    { kind: 'bot', botId: bot.id, chatId }
  )
  const item = await items.get(uid)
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
  store: TopicStore,
  params: TopicItemLinkInput
): Promise<TopicGetResult> {
  return runKeyedSerializedOperation(operations, params.topicId, async () => {
    const topic = store.getTopic(params.topicId)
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
        : await createTopicItem(runtime, topic)
    }
    return {
      topic: topic.itemUid === item?.uid ? topic : store.setItemUid(topic.id, item?.uid),
      members: store.listMembers(topic.id),
      ...(item && { item })
    }
  })
}

export async function syncTopicItem(
  runtime: TopicItemRuntime,
  store: TopicStore,
  event: TopicEventRecord
): Promise<void> {
  if (!isTopicItemProgress(event)) {
    return
  }
  await runKeyedSerializedOperation(operations, event.topicId, async () => {
    const topic = store.getTopic(event.topicId)
    if (topic) {
      await deliverTopicItemProgress(store.database, topic, event.seq, runtime.botItems)
    }
  })
}
