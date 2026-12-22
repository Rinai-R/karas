import { join } from 'node:path'
import { getAppEnvironment } from '../../../shared/app-lifecycle/app-environment'
import { BOT_ITEM_LIMITS } from '../../../shared/bots/bot-items'
import { TriggerEngine } from '../../plugins/triggers/trigger-engine'
import { runtimeBotChats } from '../../bots/bot-chat-session'
import type { TriggerBatch } from '../../plugins/triggers/trigger-journal'
import type { OrcaRuntimeService } from '../orca-runtime'
import {
  ensurePluginRuntimeForRpc,
  getPluginServiceForRpc
} from '../rpc/methods/plugins/plugin-rpc-slots'

const services = new WeakMap<object, { engine: TriggerEngine; unsubscribe?: () => void }>()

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
    const state = engine.getHost().journal.load(first.source)
    if (
      !engine.isRunning() ||
      state?.config.botId !== target ||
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

async function observePlugins(runtime: OrcaRuntimeService, engine: TriggerEngine): Promise<void> {
  await ensurePluginRuntimeForRpc()
  const plugins = getPluginServiceForRpc()
  const service = services.get(runtime)
  if (!plugins || !service || !engine.isRunning()) {
    return
  }
  const installed = new Map<string, { revision: string; remove: () => void }>()
  const refresh = (): void => {
    const keep = new Set<string>()
    for (const plugin of plugins.getDiscovered()) {
      if ('error' in plugin || !plugins.isApprovedPlugin(plugin)) {
        continue
      }
      for (const declaration of plugin.manifest.contributes.triggers ?? []) {
        const id = `${plugin.pluginKey}/${declaration.id}`
        keep.add(id)
        const previous = installed.get(id)
        const revision = JSON.stringify(declaration)
        if (previous?.revision === revision) {
          continue
        }
        previous?.remove()
        installed.delete(id)
        try {
          installed.set(id, {
            revision,
            remove: engine.registerPlugin(plugin.pluginKey, declaration)
          })
        } catch (error) {
          console.warn('[triggers] refused plugin source', id, error)
        }
      }
    }
    for (const [id, entry] of installed) {
      if (!keep.has(id)) {
        entry.remove()
        installed.delete(id)
      }
    }
  }
  service.unsubscribe = plugins.onChanged(refresh)
  refresh()
}

export function runtimePluginTriggerService(this: OrcaRuntimeService): TriggerEngine {
  const existing = services.get(this)
  if (existing) {
    return existing.engine
  }
  const engine: TriggerEngine = new TriggerEngine(
    {
      dbPath: join(getAppEnvironment().getPath('userData'), 'plugin-triggers.sqlite'),
      onDispatch: (_event, batch) => deliverItem(this, engine, batch)
    },
    () => this.bots.list().map(({ id, name }) => ({ id, name }))
  )
  services.set(this, { engine })
  engine.start()
  void observePlugins(this, engine).catch((error: unknown) =>
    console.warn('[triggers] discovery failed', error)
  )
  return engine
}

export function closeRuntimePluginTriggerService(runtime: object): void {
  const service = services.get(runtime)
  service?.unsubscribe?.()
  service?.engine.close()
}
