import { join } from 'node:path'
import { getAppEnvironment } from '../../../shared/app-lifecycle/app-environment'
import { BOT_ITEM_LIMITS } from '../../../shared/bots/bot-items'
import { TriggerEngine } from '../../plugins/triggers/trigger-engine'
import { runtimeBotChats } from '../../bots/bot-chat-session'
import type { TriggerBatch } from '../../plugins/triggers/trigger-journal'
import type { OrcaRuntimeService } from '../orca-runtime'

const services = new WeakMap<object, TriggerEngine>()

async function deliverItem(
  runtime: OrcaRuntimeService,
  engine: TriggerEngine,
  batch: TriggerBatch
): Promise<void> {
  const { target } = batch.policy
  const first = batch.events[0]!
  if (!target || !first.trusted) {
    throw new Error('Missing trusted Bot binding')
  }
  runtime.bots.assertEnabled()
  const store = runtime.botItems.store()
  if (await store.get(batch.uid)) {
    return
  }
  await runtimeBotChats(runtime).withChat(target, 'owner', async (sessionId) => {
    const state = engine.checkpoint(first.source)
    if (
      !engine.isRunning() ||
      state?.config.botId !== target ||
      state.binding !== batch.policy.binding ||
      (!state.config.enabled && state.health === 'disabled')
    ) {
      throw new Error('Trigger binding changed')
    }
    const chatId = runtime.botItems.chatRootOf(sessionId)
    const title = state.config.prompt ?? first.source
    const description = [
      title,
      first.source,
      first.convKey,
      ...batch.events.map((event) => `${event.eventType} ${JSON.stringify(event.payload)}`)
    ].join('\n')
    await store.add(
      {
        uid: batch.uid,
        ownerBotId: target,
        chatId,
        source: { kind: 'home', title: 'Home Chat' },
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
  })
}

export function runtimePluginTriggerService(this: OrcaRuntimeService): TriggerEngine {
  const existing = services.get(this)
  if (existing) {
    return existing
  }
  const engine: TriggerEngine = new TriggerEngine(
    {
      dbPath: join(getAppEnvironment().getPath('userData'), 'plugin-triggers.sqlite'),
      onDispatch: (_event, batch) => deliverItem(this, engine, batch)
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
