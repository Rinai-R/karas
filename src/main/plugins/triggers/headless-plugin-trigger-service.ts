import {
  PLUGIN_TRIGGER_LIMIT,
  pluginTriggerContributionSchema,
  pluginTriggerEventSchema,
  type PluginTriggerContribution
} from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import {
  PluginTriggerHost,
  type PluginBeforeExternalActionHook,
  type PluginBeforeRouterDispatchHook,
  type PluginTriggerEgressAction,
  type PluginTriggerEgressResult,
  type PluginTriggerHostOptions,
  type PluginTriggerIngestResult
} from './plugin-trigger-host'

import type { BatchPolicy } from './trigger-journal'

const SERVICE_GUARD_ID = 'headless-trigger-service'

export type HeadlessPluginTriggerServiceOptions = {
  host?: PluginTriggerHost
  requireRegisteredSources?: boolean
} & PluginTriggerHostOptions

export class HeadlessPluginTriggerService {
  private readonly host: PluginTriggerHost
  private readonly ownsHost: boolean
  private readonly requireRegisteredSources: boolean
  private readonly sources = new Map<string, PluginTriggerContribution>()
  private running = false
  private closed = false

  constructor(options: HeadlessPluginTriggerServiceOptions = {}) {
    if (options.host) {
      this.host = options.host
      this.ownsHost = false
    } else {
      this.host = new PluginTriggerHost({
        db: options.db,
        dbPath: options.dbPath,
        onDispatch: options.onDispatch,
        now: options.now
      })
      this.ownsHost = true
    }

    this.requireRegisteredSources = options.requireRegisteredSources ?? false
  }

  start(): void {
    if (this.closed) {
      throw new Error('HeadlessPluginTriggerService is closed')
    }
    this.running = true
    this.host.resume()
  }

  stop(): void {
    this.running = false
    this.host.pause()
  }

  isRunning(): boolean {
    return this.running
  }

  close(): void {
    if (this.closed) {
      return
    }
    this.running = false
    this.closed = true
    if (this.ownsHost) {
      this.host.close()
    }
  }

  getHost(): PluginTriggerHost {
    return this.host
  }

  registerTriggerSource(contribution: PluginTriggerContribution): () => void {
    const parsed = pluginTriggerContributionSchema.parse(contribution)
    if (this.sources.has(parsed.id)) {
      throw new Error(`Trigger source "${parsed.id}" is already registered`)
    }
    if (this.sources.size >= PLUGIN_TRIGGER_LIMIT) {
      throw new Error(`Trigger source limit (${PLUGIN_TRIGGER_LIMIT}) exceeded`)
    }

    this.sources.set(parsed.id, parsed)
    return (): void => {
      if (this.sources.get(parsed.id) === parsed) {
        this.sources.delete(parsed.id)
      }
    }
  }

  listTriggerSources(): PluginTriggerContribution[] {
    return Array.from(this.sources.values())
  }

  hasTriggerSource(source: string, eventType?: string): boolean {
    return !!this.findSource(source, eventType)
  }

  private findSource(source: string, eventType?: string): PluginTriggerContribution | undefined {
    for (const contribution of this.sources.values()) {
      if (
        contribution.source === source &&
        (eventType === undefined || contribution.eventTypes.includes(eventType))
      ) {
        return contribution
      }
    }
    return undefined
  }

  registerBeforeRouterDispatch(id: string, hook: PluginBeforeRouterDispatchHook): () => void {
    return this.host.registerBeforeRouterDispatch(id, hook)
  }

  registerBeforeExternalAction(id: string, hook: PluginBeforeExternalActionHook): () => void {
    return this.host.registerBeforeExternalAction(id, hook)
  }

  async ingest(event: unknown, policy?: BatchPolicy): Promise<PluginTriggerIngestResult> {
    if (!this.running) {
      return {
        accepted: false,
        blockedBy: SERVICE_GUARD_ID,
        reason: 'Trigger service is not running',
        code: 'service_stopped'
      }
    }

    const parsed = pluginTriggerEventSchema.safeParse(event)
    if (!parsed.success) {
      return this.host.ingestEvent(event)
    }
    const source = this.findSource(parsed.data.source, parsed.data.eventType)
    if (this.requireRegisteredSources && !source) {
      return {
        accepted: false,
        blockedBy: SERVICE_GUARD_ID,
        reason: `Trigger source "${parsed.data.source}" (${parsed.data.eventType}) is not registered`,
        code: 'unregistered_source'
      }
    }
    const trusted = parsed.data.trusted && (!source || source.defaultTrusted === true)
    return this.host.ingestEvent(
      { ...parsed.data, trusted },
      {
        debounceMs: source?.debounceMs,
        maxWaitMs: source?.maxWaitMs,
        ...policy,
        shadow: !trusted || policy?.shadow
      }
    )
  }

  async checkEgress(action: PluginTriggerEgressAction): Promise<PluginTriggerEgressResult> {
    if (!this.running) {
      return {
        allow: false,
        blockedBy: SERVICE_GUARD_ID,
        reason: 'Trigger service is not running',
        code: 'service_stopped'
      }
    }

    return this.host.evaluateEgressAction(action)
  }
}
