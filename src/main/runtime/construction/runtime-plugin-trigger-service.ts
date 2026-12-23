import { join } from 'node:path'
import { getAppEnvironment } from '../../../shared/app-lifecycle/app-environment'
import { BOT_ITEM_LIMITS } from '../../../shared/bots/bot-items'
import { TriggerEngine } from '../../plugins/triggers/trigger-engine'
import { runtimeBotChats } from '../../bots/bot-chat-session'
import { enqueueBotHomeEvent } from '../../bots/bot-home-inbox'
import { botHomeMailbox } from '../../bots/bot-home-mail'
import { TriggerInboxWriteError } from '../../plugins/triggers/plugin-trigger-host'
import type { TriggerBatch } from '../../plugins/triggers/trigger-journal'
import type { OrcaRuntimeService } from '../orca-runtime'

const services = new WeakMap<object, TriggerEngine>()

export async function deliverTriggerItem(
  runtime: OrcaRuntimeService,
  engine: Pick<TriggerEngine, 'checkpoint' | 'isRunning'>,
  batch: TriggerBatch
): Promise<void> {
  const { target } = batch.policy
  const first = batch.events[0]
  if (
    !target ||
    !first ||
    batch.events.some((event) => !event.trusted || event.source !== first.source)
  ) {
    throw new Error('Missing trusted Bot binding')
  }
  const check = () => {
    runtime.bots.assertEnabled()
    const bot = runtime.bots.list().find((entry) => entry.id === target)
    const state = engine.checkpoint(first.source)
    if (
      !bot ||
      bot.paused ||
      bot.shareViewer ||
      !engine.isRunning() ||
      state?.config.botId !== target ||
      state.binding !== batch.policy.binding ||
      (!state.config.enabled && state.health === 'disabled')
    ) {
      throw new Error('Trigger binding changed')
    }
    return { bot, title: state.config.prompt ?? first.source }
  }
  const store = runtime.botItems.store()
  const existing = await store.get(batch.uid)
  const { bot, title } = check()
  const mailbox = botHomeMailbox(target)
  const terminal = bot.surface === 'tui' || existing?.chatId === mailbox
  if (existing && !terminal) {
    return
  }
  const description = [
    title,
    first.source,
    first.convKey,
    ...batch.events.map((event) => `${event.eventType} ${JSON.stringify(event.payload)}`)
  ].join('\n')
  const create = async (chatId: string) => {
    check()
    await store.add(
      {
        uid: batch.uid,
        ownerBotId: target,
        chatId,
        source: { kind: 'home', title: terminal ? 'Home' : 'Home Chat' },
        title: title.replace(/\s+/g, ' ').slice(0, BOT_ITEM_LIMITS.title),
        description: description.slice(0, BOT_ITEM_LIMITS.description),
        status: 'planned',
        links: []
      },
      { kind: 'bot', botId: target, chatId }
    )
    const item = await store.get(batch.uid)
    if (!item) {
      throw new Error('Trigger item disappeared')
    }
    runtime.botItems.numbers.saw(item.number)
    runtime.botItems.changed([item])
    return item
  }
  if (!terminal) {
    await runtimeBotChats(runtime).withChat(target, 'owner', async (sessionId) => {
      await create(runtime.botItems.chatRootOf(sessionId))
    })
    return
  }
  const item = existing ?? (await create(mailbox))
  if (
    item.ownerBotId !== target ||
    item.actsForAccounts !== null ||
    (item.chatId !== mailbox && item.chatId !== bot.chatSessionId)
  ) {
    throw new Error('Trigger item belongs to another Home')
  }
  check()
  try {
    await enqueueBotHomeEvent(runtime, {
      botId: target,
      source: 'trigger',
      sourceKey: batch.uid,
      messageId: batch.uid,
      body: `Item ${item.number}\n${description}`
    })
  } catch (cause) {
    throw new TriggerInboxWriteError('Could not queue the trigger item', { cause })
  }
}

export function runtimePluginTriggerService(this: OrcaRuntimeService): TriggerEngine {
  const existing = services.get(this)
  if (existing) {
    return existing
  }
  const engine: TriggerEngine = new TriggerEngine(
    {
      dbPath: join(getAppEnvironment().getPath('userData'), 'plugin-triggers.sqlite'),
      onDispatch: (_event, batch) => deliverTriggerItem(this, engine, batch)
    },
    () => this.bots.list().map(({ id, name }) => ({ id, name }))
  )
  services.set(this, engine)
  engine.start()
  return engine
}

export function closeRuntimePluginTriggerService(runtime: object): void {
  services.get(runtime)?.close()
  services.delete(runtime)
}
