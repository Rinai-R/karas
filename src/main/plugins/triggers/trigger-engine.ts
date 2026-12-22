import type {
  TriggerRequest,
  TriggerSnapshot,
  TriggerSourceView
} from '../../../shared/automations/trigger-management'
import type {
  PluginTriggerContribution,
  PluginTriggerEvent
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import { HeadlessPluginTriggerService } from './headless-plugin-trigger-service'
import type { PluginTriggerHostOptions, PluginTriggerIngestResult } from './plugin-trigger-host'
import { isPush, type PluginTriggerDriver } from './trigger-instance'
import type { TriggerCheckpoint } from './trigger-journal'
import { TriggerRegistry } from './trigger-registry'
import { metadata, pluginDefinitions } from './trigger-templates'

export type { PluginTriggerDriver }

export class TriggerEngine extends HeadlessPluginTriggerService {
  private readonly registry: TriggerRegistry
  private discovery?: Promise<void>

  constructor(
    options: PluginTriggerHostOptions,
    private readonly bots: () => TriggerSnapshot['bots']
  ) {
    super({
      ...options,
      requireRegisteredSources: true,
      allowBatch: (event, policy, stage) =>
        !!this.registry.active.get(event.source)?.allows(event, policy, stage) &&
        (options.allowBatch?.(event, policy, stage) ?? true)
    })
    this.registry = new TriggerRegistry(this, options.now ?? Date.now, (bot) =>
      this.bots().some(({ id }) => id === bot)
    )
    this.registerBeforeRouterDispatch('source-trust', (event) => {
      const entry = this.registry.active.get(event.source)
      if (!entry || (event.trusted && !entry.definition.template.defaultTrusted)) {
        return { allow: false, reason: 'Source is not trusted' }
      }
      if (!event.trusted && entry.definition.template.defaultTrusted) {
        return { allow: false, reason: 'Untrusted event' }
      }
      return { allow: true }
    })
    this.registerBeforeExternalAction('bound-bot', (action) =>
      action.kind === 'bot.item' &&
      action.trusted &&
      this.bots().some(({ id }) => id === action.target)
        ? { allow: true }
        : { allow: false, reason: 'Only trusted delivery to a known Bot is permitted' }
    )
  }

  setPluginDiscovery(ready: Promise<void>): void {
    this.discovery = this.registry.discover(ready).catch((error: unknown) => {
      if (this.isRunning()) {
        console.warn('[triggers] plugin discovery failed', error)
      }
    })
  }

  checkpoint(id: string): TriggerCheckpoint | undefined {
    return this.registry.active.get(id)?.state ?? this.registry.unavailable.get(id)
  }

  override start(): void {
    if (this.isRunning()) {
      return
    }
    super.start()
    if (this.registry.loaded) {
      for (const entry of this.registry.active.values()) {
        entry.start()
      }
    }
  }

  override stop(): void {
    super.stop()
    for (const entry of this.registry.active.values()) {
      entry.stop()
    }
  }

  override close(): void {
    this.stop()
    super.close()
  }

  registerPlugin(
    pluginId: string,
    pluginVersion: string,
    contributions: readonly PluginTriggerContribution[],
    driver?: PluginTriggerDriver
  ): () => void {
    return this.registry.register(pluginDefinitions(pluginId, pluginVersion, contributions, driver))
  }

  async push(
    id: string,
    event: PluginTriggerEvent,
    cursor?: string
  ): Promise<PluginTriggerIngestResult> {
    await this.registry.ready
    const entry = this.registry.active.get(id)
    if (!entry) {
      throw new Error('Unknown trigger')
    }
    return entry.push(event, cursor)
  }

  async pushPlugin(
    pluginId: string,
    contributionId: string,
    event: PluginTriggerEvent,
    cursor?: string,
    instanceId?: string
  ): Promise<PluginTriggerIngestResult[]> {
    if (!this.registry.loaded) {
      await this.registry.ready
    }
    const definition = this.registry.templates.get(`${pluginId}:${contributionId}`)
    if (!definition || definition.template.pluginId !== pluginId || !isPush(definition.template)) {
      throw new Error('Unknown plugin push stream')
    }
    if (instanceId !== undefined) {
      const entry = this.registry.active.get(instanceId)
      if (entry?.definition !== definition) {
        throw new Error('Unknown plugin trigger instance')
      }
      return [await entry.push(event, cursor)]
    }
    const deliveries: Promise<PluginTriggerIngestResult>[] = []
    for (const entry of this.registry.active.values()) {
      if (entry.definition === definition && entry.state.config.enabled) {
        deliveries.push(entry.push(event, cursor))
      }
    }
    return Promise.all(deliveries)
  }

  async manage(request: TriggerRequest): Promise<TriggerSnapshot> {
    const { active, unavailable, ready } = this.registry
    await ready
    this.discovery ??= this.registry.discover()
    await this.discovery
    let result: string | undefined
    let createdId: string | undefined
    if (request.op === 'create') {
      createdId = await this.registry.create(request.templateId, request.patch)
    } else if (request.op === 'delete') {
      await this.registry.remove(request.id)
    } else if (request.op === 'configure' || request.op === 'test') {
      const entry = active.get(request.id)
      if (!entry) {
        throw new Error(unavailable.has(request.id) ? 'Plugin unavailable' : 'Unknown trigger')
      }
      if (request.op === 'configure') {
        await entry.configure(request.patch, this.registry.knownBot)
      } else {
        result = await entry.test(request.dryRun, request.key)
      }
    }
    const { last, history } = await this.getHost().journal.call('activity')
    const sources = Array.from(active.values(), ({ id, definition, state }): TriggerSourceView => ({
      id,
      ...(state.instance ?? metadata(definition.template)),
      name: state.config.name ?? definition.template.title ?? definition.template.description,
      removable: !!state.instance,
      enabled: state.config.enabled === true,
      shadow: !definition.template.defaultTrusted,
      config: { ...state.config },
      health: state.health,
      cursor: state.cursor,
      lastAt: last.get(id) ?? null
    }))
    for (const [id, state] of unavailable) {
      if (state.instance?.pluginId) {
        sources.push({
          id,
          ...state.instance,
          name: state.config.name ?? state.instance.description,
          removable: true,
          enabled: false,
          shadow: true,
          config: { ...state.config, enabled: false },
          health: 'plugin unavailable',
          cursor: state.cursor,
          lastAt: last.get(id) ?? null
        })
      }
    }
    const templates = Array.from(this.registry.templates.values(), ({ template }) => template)
    return { sources, templates, bots: this.bots(), history, result, createdId }
  }
}
